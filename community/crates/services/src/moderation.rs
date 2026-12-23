//! Moderation: báo cáo + snapshot, hàng đợi duyệt, pre-moderation, hành động mod, silence/suspend, modlog.
//!
//! Bất biến: MỌI thay đổi trạng thái do mod/hệ thống đi qua `apply` — trạng thái, bộ đếm, modlog và outbox
//! cùng một transaction (một lỗi ở bất kỳ bước nào hoàn tác tất cả).
use domain::policy::{
    Action, CommunityRole, ContentStatus, Target, can, can_flag, can_sanction, is_staff,
    premod_exempt,
};
use serde::Serialize;
use sqlx::{Postgres, Transaction};
use store::{Db, outbox};
use uuid::Uuid;

use crate::{common::*, qa::ServiceError};

/// Số người báo cáo khác nhau để tự động ẩn (hằng cố định — spec không bắt chước công thức của Discourse).
pub const AUTO_HIDE_THRESHOLD: i64 = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Question,
    Answer,
    Comment,
    Topic,
    Post,
    ChatMessage,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "question" => Self::Question,
            "answer" => Self::Answer,
            "comment" => Self::Comment,
            "topic" => Self::Topic,
            "post" => Self::Post,
            "chat_message" => Self::ChatMessage,
            _ => return None,
        })
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Question => "question",
            Self::Answer => "answer",
            Self::Comment => "comment",
            Self::Topic => "topic",
            Self::Post => "post",
            Self::ChatMessage => "chat_message",
        }
    }
    fn table(self) -> &'static str {
        match self {
            Self::Question => "questions",
            Self::Answer => "answers",
            Self::Comment => "comments",
            Self::Topic => "topics",
            Self::Post => "posts",
            Self::ChatMessage => "chat_messages",
        }
    }
    /// Cột uuid định danh nội dung (khóa chính của chat_messages là bigint).
    fn id_col(self) -> &'static str {
        if self == Self::ChatMessage {
            "uid"
        } else {
            "id"
        }
    }
    fn is_public(self, status: &str) -> bool {
        match self {
            Self::Question => matches!(status, "open" | "closed"),
            Self::Topic => matches!(status, "open" | "closed" | "archived"),
            _ => status == "visible",
        }
    }
    /// Trạng thái "đã gỡ bởi mod/tác giả".
    fn removed(self) -> &'static str {
        match self {
            Self::Topic | Self::Post | Self::ChatMessage => "removed",
            _ => "deleted",
        }
    }
    fn default_public(self) -> &'static str {
        match self {
            Self::Question | Self::Topic => "open",
            _ => "visible",
        }
    }
    fn has_status_before(self) -> bool {
        matches!(self, Self::Question | Self::Topic)
    }
}

struct Tgt {
    community_id: Uuid,
    author_id: Uuid,
    status: String,
    status_before: Option<String>,
    object_kind: &'static str,
    object_id: Uuid,
    text: String,
}

async fn load_target(
    tx: &mut Transaction<'_, Postgres>,
    kind: Kind,
    id: Uuid,
) -> Result<Option<Tgt>, sqlx::Error> {
    let sql = match kind {
        Kind::Question => "SELECT community_id, author_id, status, status_before, id, left(title || E'\\n' || body_md, 4000) FROM questions WHERE id = $1",
        Kind::Answer => "SELECT community_id, author_id, status, NULL::text, question_id, left(body_md, 4000) FROM answers WHERE id = $1",
        Kind::Comment => "SELECT c.community_id, c.author_id, c.status, NULL::text,
                COALESCE(c.question_id, (SELECT a.question_id FROM answers a WHERE a.id = c.answer_id)), c.body FROM comments c WHERE c.id = $1",
        Kind::Topic => "SELECT community_id, author_id, status, status_before, id, left(title, 4000) FROM topics WHERE id = $1",
        Kind::Post => "SELECT community_id, author_id, status, NULL::text, topic_id, left(body_md, 4000) FROM posts WHERE id = $1",
        Kind::ChatMessage => "SELECT m.community_id, m.author_id, m.status, NULL::text, m.topic_id, left(t.title || E'\\n' || m.body_md, 4000)
                FROM chat_messages m JOIN chat_topics t ON t.id = m.topic_id WHERE m.uid = $1",
    };
    let r: Option<(Uuid, Uuid, String, Option<String>, Uuid, String)> = sqlx::query_as(sql)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?;
    Ok(r.map(
        |(community_id, author_id, status, status_before, object_id, text)| Tgt {
            community_id,
            author_id,
            status,
            status_before,
            object_kind: match kind {
                Kind::Topic | Kind::Post => "topic",
                Kind::ChatMessage => "chat_topic",
                _ => "question",
            },
            object_id,
            text,
        },
    ))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    Hide,
    Remove,
    Restore,
    Approve,
    Reject,
}
impl Act {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "hide" => Self::Hide,
            "remove" => Self::Remove,
            "restore" => Self::Restore,
            _ => return None,
        })
    }
    fn modlog_kind(self) -> &'static str {
        match self {
            Self::Hide => "hide",
            Self::Remove => "remove",
            Self::Restore => "restore",
            Self::Approve => "approve",
            Self::Reject => "reject",
        }
    }
}

/// Điểm DUY NHẤT đổi trạng thái do moderation. `actor = None` ⇒ hệ thống (tự động ẩn).
async fn apply(
    tx: &mut Transaction<'_, Postgres>,
    actor: Option<Uuid>,
    kind: Kind,
    id: Uuid,
    t: &Tgt,
    act: Act,
    reason: &str,
) -> Result<(), ServiceError> {
    let from = t.status.as_str();
    let public = kind.is_public(from);
    let to: String = match act {
        Act::Hide if public => "hidden".into(),
        Act::Remove if public || from == "hidden" || from == "pending" => kind.removed().into(),
        Act::Reject if from == "pending" => kind.removed().into(),
        Act::Restore if from == "hidden" || from == kind.removed() => t
            .status_before
            .clone()
            .filter(|s| kind.is_public(s))
            .unwrap_or_else(|| kind.default_public().into()),
        Act::Approve if from == "pending" => kind.default_public().into(),
        _ => {
            return Err(ServiceError::Conflict(
                "Trạng thái hiện tại không cho phép thao tác này",
            ));
        }
    };
    // Nhớ trạng thái công khai trước khi rời đi để khôi phục đúng.
    let before = (kind.is_public(from) && !kind.is_public(&to)).then(|| from.to_string());
    let set_before = if kind.has_status_before() {
        ", status_before = COALESCE($4, status_before)"
    } else {
        ""
    };
    let sql = format!(
        "UPDATE {} SET status = $3{set_before} WHERE {} = $1 AND status = $2",
        kind.table(),
        kind.id_col()
    );
    let n = sqlx::query(&sql);
    let n = if kind.has_status_before() {
        n.bind(id).bind(from).bind(&to).bind(before)
    } else {
        n.bind(id).bind(from).bind(&to)
    }
    .execute(&mut **tx)
    .await?
    .rows_affected();
    if n != 1 {
        return Err(ServiceError::Conflict(
            "Nội dung vừa thay đổi, vui lòng tải lại",
        ));
    }
    // Bộ đếm câu trả lời của câu hỏi chỉ tính câu trả lời công khai.
    let now_public = kind.is_public(&to);
    if kind == Kind::Answer && public != now_public {
        if now_public {
            sqlx::query("UPDATE questions SET answer_count = answer_count + 1, last_activity_at = now() WHERE id = $1")
                .bind(t.object_id)
                .execute(&mut **tx)
                .await?;
        } else {
            sqlx::query("UPDATE questions SET answer_count = GREATEST(answer_count - 1, 0), accepted_answer_id = NULLIF(accepted_answer_id, $2) WHERE id = $1")
                .bind(t.object_id)
                .bind(id)
                .execute(&mut **tx)
                .await?;
        }
    }
    if act == Act::Approve {
        // Nội dung vừa công khai ⇒ lúc này mới phát sự kiện (thông báo/theo dõi chỉ chạy cho nội dung công khai).
        publish_created(tx, kind, id, t).await?;
    } else if kind == Kind::ChatMessage && public != now_public {
        crate::chat::message_changed(tx, id).await?;
    }
    sqlx::query("INSERT INTO modlog(community_id, actor_id, kind, target_kind, target_id, reason, is_revert) VALUES ($1,$2,$3,$4,$5,$6,$7)")
        .bind(t.community_id)
        .bind(actor)
        .bind(act.modlog_kind())
        .bind(kind.as_str())
        .bind(id.to_string())
        .bind(reason)
        .bind(act == Act::Restore)
        .execute(&mut **tx)
        .await?;
    if actor != Some(t.author_id) {
        outbox::enqueue(
            tx,
            "moderation.action",
            &serde_json::json!({
                "community_id": t.community_id, "actor_id": actor, "author_id": t.author_id,
                "target_author_id": t.author_id, "object_kind": t.object_kind, "object_id": t.object_id,
                "action": act.modlog_kind(),
            }),
        )
        .await?;
    }
    Ok(())
}

async fn publish_created(
    tx: &mut Transaction<'_, Postgres>,
    kind: Kind,
    id: Uuid,
    t: &Tgt,
) -> Result<(), ServiceError> {
    let c = t.community_id;
    let a = t.author_id;
    match kind {
        Kind::Question => {
            outbox::enqueue(
                tx,
                "question.created",
                &serde_json::json!({ "question_id": id, "community_id": c, "author_id": a }),
            )
            .await?;
        }
        Kind::Answer => {
            outbox::enqueue(tx, "answer.created", &serde_json::json!({ "answer_id": id, "question_id": t.object_id, "community_id": c, "author_id": a })).await?;
        }
        Kind::Topic => {
            // Bài đầu tiên của topic được duyệt cùng topic.
            sqlx::query("UPDATE posts SET status = 'visible' WHERE topic_id = $1 AND post_number = 1 AND status = 'pending'")
                .bind(id)
                .execute(&mut **tx)
                .await?;
            outbox::enqueue(
                tx,
                "topic.created",
                &serde_json::json!({ "topic_id": id, "community_id": c, "author_id": a }),
            )
            .await?;
        }
        Kind::Post => {
            let (n, r): (i32, Option<i32>) =
                sqlx::query_as("SELECT post_number, reply_to_post_number FROM posts WHERE id = $1")
                    .bind(id)
                    .fetch_one(&mut **tx)
                    .await?;
            outbox::enqueue(tx, "post.created", &serde_json::json!({ "post_id": id, "topic_id": t.object_id, "post_number": n, "reply_to_post_number": r, "community_id": c, "author_id": a })).await?;
        }
        Kind::ChatMessage => crate::chat::publish_approved(tx, id).await?,
        Kind::Comment => {}
    }
    Ok(())
}

// ------------------------------------------------------ pre-moderation ----

/// Nội dung mới của người dùng này có phải chờ duyệt không? Expert trở lên được miễn.
/// Bật bởi: community.pre_moderation, category.pre_moderation, hoặc người dùng chưa đủ N nội dung công khai trong community.
pub async fn needs_premod(
    tx: &mut Transaction<'_, Postgres>,
    actor: &domain::policy::Actor,
    community_id: Uuid,
    user_id: Uuid,
    category_id: Option<Uuid>,
) -> Result<bool, ServiceError> {
    if premod_exempt(actor) {
        return Ok(false);
    }
    let (community, newcomer, category): (bool, i32, bool) = sqlx::query_as(
        "SELECT c.pre_moderation, c.newcomer_premod_posts,
                COALESCE((SELECT g.pre_moderation FROM categories g WHERE g.id = $2 AND g.community_id = c.id), false)
         FROM communities c WHERE c.id = $1",
    )
    .bind(community_id)
    .bind(category_id)
    .fetch_one(&mut **tx)
    .await?;
    if community || category {
        return Ok(true);
    }
    if newcomer <= 0 {
        return Ok(false);
    }
    let done: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM questions WHERE community_id=$1 AND author_id=$2 AND status IN ('open','closed'))
              + (SELECT count(*) FROM answers   WHERE community_id=$1 AND author_id=$2 AND status = 'visible')
              + (SELECT count(*) FROM topics    WHERE community_id=$1 AND author_id=$2 AND status IN ('open','closed','archived'))
              + (SELECT count(*) FROM posts     WHERE community_id=$1 AND author_id=$2 AND status = 'visible' AND post_number > 1)
              + (SELECT count(*) FROM (SELECT 1 FROM chat_messages WHERE community_id=$1 AND author_id=$2 AND status = 'visible' LIMIT $3) c)",
    )
    .bind(community_id)
    .bind(user_id)
    .bind(i64::from(newcomer))
    .fetch_one(&mut **tx)
    .await?;
    Ok(done < i64::from(newcomer))
}

/// Đưa nội dung `pending` vào hàng đợi duyệt (gọi trong transaction tạo nội dung).
pub async fn submit_premod(
    tx: &mut Transaction<'_, Postgres>,
    community_id: Uuid,
    kind: Kind,
    id: Uuid,
) -> Result<(), ServiceError> {
    sqlx::query("INSERT INTO review_items(community_id, kind, target_kind, target_id) VALUES ($1,'pre_moderation',$2,$3)")
        .bind(community_id)
        .bind(kind.as_str())
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

// ------------------------------------------------------------- báo cáo ----

/// Báo cáo nội dung. Idempotent theo người báo cáo. Snapshot nội dung LÚC báo cáo được lưu và không đổi khi tác giả sửa bài.
pub async fn flag(
    db: &Db,
    user_id: Uuid,
    kind: Kind,
    id: Uuid,
    reason: &str,
) -> Result<(), ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let t = load_target(&mut tx, kind, id)
        .await?
        .ok_or(ServiceError::NotFound)?;
    let actor = actor_for(&mut tx, user_id, t.community_id).await?;
    let target = Target {
        status: status_of(&t.status),
        is_author: t.author_id == user_id,
    };
    if !can(&actor, Action::Read, &target) {
        return Err(ServiceError::NotFound);
    }
    if !can_flag(&actor) || t.author_id == user_id {
        return Err(ServiceError::Forbidden);
    }
    let reason = reason.trim();
    if !(3..=500).contains(&reason.chars().count()) {
        return Err(ServiceError::Invalid("Lý do báo cáo dài 3–500 ký tự"));
    }
    if !kind.is_public(&t.status) {
        return Err(ServiceError::Conflict(
            "Nội dung không còn ở trạng thái công khai",
        ));
    }
    // Đường hẹp duy nhất cho người báo cáo (SECURITY DEFINER, migration 0005): người báo cáo không đọc/ghi trực tiếp
    // review_items/flags. Hàng review item bị khóa tới hết transaction ⇒ đếm và tự ẩn được tuần tự hóa.
    let n: i64 = sqlx::query_scalar("SELECT flag_submit($1,$2,$3,$4,$5)")
        .bind(t.community_id)
        .bind(kind.as_str())
        .bind(id)
        .bind(reason)
        .bind(&t.text)
        .fetch_one(&mut *tx)
        .await
        .map(|c: i32| i64::from(c))?;
    if n >= AUTO_HIDE_THRESHOLD {
        // Đọc lại sau khi khóa: có thể request khác đã ẩn rồi.
        if let Some(cur) = load_target(&mut tx, kind, id).await?
            && kind.is_public(&cur.status)
        {
            apply(
                &mut tx,
                None,
                kind,
                id,
                &cur,
                Act::Hide,
                "Tự động ẩn: đủ số báo cáo, chờ điều hành viên xác nhận",
            )
            .await?;
        }
    }
    tx.commit().await?;
    Ok(())
}

// ------------------------------------------------------ hành động của mod ----

/// Nạp actor cho thao tác của staff. Không phải thành viên ⇒ NotFound (không lộ sự tồn tại của community);
/// thành viên thường ⇒ Forbidden. `write` = thao tác ghi, cần quyền ghi đầy đủ (moderator chỉ-đọc không ghi được).
async fn staff_ctx(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    community_id: Uuid,
    write: bool,
) -> Result<domain::policy::Actor, ServiceError> {
    let actor = actor_for(tx, user_id, community_id).await?;
    let open = Target {
        status: ContentStatus::Open,
        is_author: false,
    };
    if !can(&actor, Action::Read, &open) {
        return Err(ServiceError::NotFound);
    }
    let ok = if write {
        can(&actor, Action::Moderate, &open)
    } else {
        is_staff(&actor)
    };
    if !ok {
        return Err(ServiceError::Forbidden);
    }
    Ok(actor)
}

/// Staff ẩn / gỡ / khôi phục nội dung trực tiếp. Lý do bắt buộc.
pub async fn moderate(
    db: &Db,
    user_id: Uuid,
    kind: Kind,
    id: Uuid,
    act: Act,
    reason: Option<&str>,
) -> Result<(), ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let t = load_target(&mut tx, kind, id)
        .await?
        .ok_or(ServiceError::NotFound)?;
    let actor = actor_for(&mut tx, user_id, t.community_id).await?;
    if !can(
        &actor,
        Action::Read,
        &Target {
            status: status_of(&t.status),
            is_author: t.author_id == user_id,
        },
    ) {
        return Err(ServiceError::NotFound);
    }
    if !can(
        &actor,
        Action::Moderate,
        &Target {
            status: status_of(&t.status),
            is_author: false,
        },
    ) {
        return Err(ServiceError::Forbidden);
    }
    let reason = require_reason(reason)?;
    // Khóa dòng rồi đọc lại trạng thái để chống ghi đè lẫn nhau.
    sqlx::query(&format!(
        "SELECT 1 FROM {} WHERE {} = $1 FOR UPDATE",
        kind.table(),
        kind.id_col()
    ))
    .bind(id)
    .execute(&mut *tx)
    .await?;
    let t = load_target(&mut tx, kind, id)
        .await?
        .ok_or(ServiceError::NotFound)?;
    apply(&mut tx, Some(user_id), kind, id, &t, act, reason).await?;
    tx.commit().await?;
    Ok(())
}

// --------------------------------------------------------- hàng đợi duyệt ----

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ReviewItemView {
    pub id: i64,
    /// flag | pre_moderation
    pub kind: String,
    pub target_kind: String,
    pub target_id: Uuid,
    /// question | topic | chat_topic — đối tượng để mở trang.
    pub object_kind: Option<String>,
    pub object_id: Option<Uuid>,
    pub status: String,
    pub flag_count: i32,
    /// Lý do của các báo cáo (không kèm danh tính người báo cáo).
    pub reasons: Vec<String>,
    /// Nội dung LÚC báo cáo đầu tiên (không đổi khi tác giả sửa).
    pub snapshot: Option<String>,
    /// Nội dung hiện tại (rút gọn); None nếu đã bị xóa khỏi DB.
    pub current_excerpt: Option<String>,
    pub current_status: Option<String>,
    pub author_name: Option<String>,
    pub created_at: String,
    /// Tệp của nội dung, gồm cả tệp tác giả đã bỏ ra sau khi bị báo cáo.
    pub attachments: Vec<crate::attachments::AttachmentView>,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ReviewQueue {
    pub items: Vec<ReviewItemView>,
    pub next_before: Option<i64>,
}

pub async fn review_queue(
    db: &Db,
    user_id: Uuid,
    community_id: Uuid,
    status: Option<&str>,
    before: Option<i64>,
    limit: i64,
) -> Result<ReviewQueue, ServiceError> {
    let status = status.unwrap_or("pending");
    if !matches!(status, "pending" | "approved" | "rejected" | "dismissed") {
        return Err(ServiceError::Invalid("status không hợp lệ"));
    }
    let limit = limit.clamp(1, 50);
    let mut tx = db.begin_as(user_id).await?;
    staff_ctx(&mut tx, user_id, community_id, false).await?;
    let rows: Vec<(i64, String, String, Uuid, String, i32, String)> = sqlx::query_as(
        "SELECT id, kind, target_kind, target_id, status, flag_count, created_at::text FROM review_items
         WHERE community_id = $1 AND status = $2 AND ($3::bigint IS NULL OR id < $3) ORDER BY id DESC LIMIT $4",
    )
    .bind(community_id)
    .bind(status)
    .bind(before)
    .bind(limit + 1)
    .fetch_all(&mut *tx)
    .await?;
    let page: Vec<_> = rows.iter().take(limit as usize).collect();
    // Gộp theo lô (thay vì 1 truy vấn flags + 1 truy vấn users cho mỗi mục).
    let ids: Vec<i64> = page.iter().map(|r| r.0).collect();
    let flag_rows: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT review_item_id, reason, snapshot_text FROM flags WHERE review_item_id = ANY($1) ORDER BY id",
    )
    .bind(&ids)
    .fetch_all(&mut *tx)
    .await?;
    let mut targets = Vec::with_capacity(page.len());
    for r in &page {
        targets.push(match Kind::parse(&r.2) {
            Some(k) => load_target(&mut tx, k, r.3).await?,
            None => None,
        });
    }
    let target_ids: Vec<Uuid> = page.iter().map(|r| r.3).collect();
    let mut files = crate::attachments::for_review(&mut tx, &target_ids).await?;
    let author_ids: Vec<Uuid> = targets.iter().flatten().map(|c| c.author_id).collect();
    let names: std::collections::HashMap<Uuid, String> = sqlx::query_as::<_, (Uuid, String)>(
        "SELECT id, display_name FROM users WHERE id = ANY($1)",
    )
    .bind(&author_ids)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .collect();
    let mut items = Vec::new();
    for ((id, kind, target_kind, target_id, st, flag_count, created_at), cur) in
        page.into_iter().zip(targets)
    {
        let flags: Vec<&(i64, String, String)> = flag_rows.iter().filter(|f| f.0 == *id).collect();
        items.push(ReviewItemView {
            id: *id,
            kind: kind.clone(),
            target_kind: target_kind.clone(),
            target_id: *target_id,
            object_kind: cur.as_ref().map(|c| c.object_kind.to_string()),
            object_id: cur.as_ref().map(|c| c.object_id),
            status: st.clone(),
            flag_count: *flag_count,
            reasons: flags.iter().map(|f| f.1.clone()).collect(),
            snapshot: flags.first().map(|f| crate::markdown::hide_file_refs(&f.2)),
            current_excerpt: cur.as_ref().map(|c| {
                crate::markdown::hide_file_refs(&c.text)
                    .chars()
                    .take(500)
                    .collect()
            }),
            current_status: cur.as_ref().map(|c| c.status.clone()),
            author_name: cur.as_ref().and_then(|c| names.get(&c.author_id).cloned()),
            created_at: created_at.clone(),
            attachments: files
                .extract_if(.., |f| f.0 == *target_id)
                .map(|f| f.1)
                .collect(),
        });
    }
    tx.rollback().await?;
    let next_before = (rows.len() as i64 > limit)
        .then(|| items.last().map(|i| i.id))
        .flatten();
    Ok(ReviewQueue { items, next_before })
}

/// Xử lý một mục. flag: `dismiss` | `remove`; pre_moderation: `approve` | `reject`.
pub async fn resolve(
    db: &Db,
    user_id: Uuid,
    item_id: i64,
    action: &str,
    reason: Option<&str>,
) -> Result<(), ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let it: Option<(Uuid, String, String, Uuid)> = sqlx::query_as(
        "SELECT community_id, kind, target_kind, target_id FROM review_items WHERE id = $1",
    )
    .bind(item_id)
    .fetch_optional(&mut *tx)
    .await?;
    let (community_id, kind, target_kind, target_id) = it.ok_or(ServiceError::NotFound)?;
    staff_ctx(&mut tx, user_id, community_id, true).await?; // người ngoài ⇒ 404, thành viên thường ⇒ 403
    let locked: String =
        sqlx::query_scalar("SELECT status FROM review_items WHERE id = $1 FOR UPDATE")
            .bind(item_id)
            .fetch_one(&mut *tx)
            .await?;
    if locked != "pending" {
        return Err(ServiceError::Conflict("Mục này đã được xử lý"));
    }
    let k = Kind::parse(&target_kind).ok_or(ServiceError::Invalid("target_kind"))?;
    let t = load_target(&mut tx, k, target_id).await?;
    let (new_status, act, default_reason) = match (kind.as_str(), action) {
        ("flag", "dismiss") => ("dismissed", None, "Báo cáo không có cơ sở"),
        ("flag", "remove") => ("approved", Some(Act::Remove), ""),
        ("pre_moderation", "approve") => ("approved", Some(Act::Approve), "Đã duyệt"),
        ("pre_moderation", "reject") => ("rejected", Some(Act::Reject), ""),
        _ => {
            return Err(ServiceError::Invalid(
                "Hành động không hợp lệ cho loại mục này",
            ));
        }
    };
    let reason = if default_reason.is_empty() {
        require_reason(reason)?.to_string()
    } else {
        reason
            .map(str::trim)
            .filter(|r| r.chars().count() >= 3)
            .unwrap_or(default_reason)
            .to_string()
    };
    match (act, t) {
        (Some(a), Some(t)) => apply(&mut tx, Some(user_id), k, target_id, &t, a, &reason).await?,
        (Some(_), None) => return Err(ServiceError::Conflict("Nội dung không còn tồn tại")),
        (None, Some(t)) => {
            // Bỏ qua báo cáo: nội dung đã bị tự động ẩn thì được khôi phục; ghi modlog 'dismiss' (+ 'restore' nếu có).
            sqlx::query("INSERT INTO modlog(community_id, actor_id, kind, target_kind, target_id, reason) VALUES ($1,$2,'dismiss',$3,$4,$5)")
                .bind(community_id).bind(user_id).bind(&target_kind).bind(target_id.to_string()).bind(&reason)
                .execute(&mut *tx).await?;
            if t.status == "hidden" {
                apply(
                    &mut tx,
                    Some(user_id),
                    k,
                    target_id,
                    &t,
                    Act::Restore,
                    "Khôi phục sau khi bỏ qua báo cáo",
                )
                .await?;
            }
        }
        (None, None) => {
            sqlx::query("INSERT INTO modlog(community_id, actor_id, kind, target_kind, target_id, reason) VALUES ($1,$2,'dismiss',$3,$4,$5)")
                .bind(community_id).bind(user_id).bind(&target_kind).bind(target_id.to_string()).bind(&reason)
                .execute(&mut *tx).await?;
        }
    }
    sqlx::query(
        "UPDATE review_items SET status = $2, resolved_by = $3, resolved_at = now() WHERE id = $1",
    )
    .bind(item_id)
    .bind(new_status)
    .bind(user_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(())
}

// ---------------------------------------------------- silence / suspend ----

#[derive(Debug, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct SanctionView {
    pub id: i64,
    pub user_id: Uuid,
    pub user_name: String,
    pub kind: String,
    pub reason: String,
    pub created_by_name: Option<String>,
    pub created_at: String,
    pub expires_at: Option<String>,
    pub revoked_at: Option<String>,
    /// Còn hiệu lực tại thời điểm đọc (chưa thu hồi, chưa hết hạn).
    pub active: bool,
}

const S_SQL: &str = "SELECT s.id, s.user_id, u.display_name AS user_name, s.kind, s.reason, cb.display_name AS created_by_name,
        s.created_at::text AS created_at, s.expires_at::text AS expires_at, s.revoked_at::text AS revoked_at,
        (s.revoked_at IS NULL AND (s.expires_at IS NULL OR s.expires_at > now())) AS active
    FROM user_sanctions s JOIN users u ON u.id = s.user_id LEFT JOIN users cb ON cb.id = s.created_by";

/// `hours` = None ⇒ không thời hạn; nếu có thì 1..=8760.
pub async fn sanction(
    db: &Db,
    user_id: Uuid,
    community_id: Uuid,
    target: Uuid,
    kind: &str,
    reason: Option<&str>,
    hours: Option<i64>,
) -> Result<SanctionView, ServiceError> {
    if !matches!(kind, "silence" | "suspend") {
        return Err(ServiceError::Invalid("kind phải là silence hoặc suspend"));
    }
    if let Some(h) = hours
        && !(1..=8760).contains(&h)
    {
        return Err(ServiceError::Invalid("Thời hạn 1–8760 giờ"));
    }
    let mut tx = db.begin_as(user_id).await?;
    let actor = staff_ctx(&mut tx, user_id, community_id, true).await?;
    let reason = require_reason(reason)?;
    let trole: Option<String> = sqlx::query_scalar("SELECT role FROM memberships WHERE community_id=$1 AND user_id=$2 AND (valid_to IS NULL OR valid_to > now())")
        .bind(community_id)
        .bind(target)
        .fetch_optional(&mut *tx)
        .await?;
    // Không thành viên ≡ không tồn tại (không dò được người dùng ngoài community).
    let trole = trole.ok_or(ServiceError::NotFound)?;
    let trole = match trole.as_str() {
        "admin" => CommunityRole::Admin,
        "moderator" => CommunityRole::Moderator,
        "expert" => CommunityRole::Expert,
        _ => CommunityRole::Member,
    };
    if target == user_id || !can_sanction(&actor, trole) {
        return Err(ServiceError::Forbidden);
    }
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO user_sanctions(user_id, community_id, kind, reason, created_by, expires_at)
         VALUES ($1,$2,$3,$4,$5, CASE WHEN $6::bigint IS NULL THEN NULL ELSE now() + make_interval(hours => $6::int) END) RETURNING id",
    )
    .bind(target)
    .bind(community_id)
    .bind(kind)
    .bind(reason)
    .bind(user_id)
    .bind(hours)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO modlog(community_id, actor_id, kind, target_kind, target_id, reason) VALUES ($1,$2,$3,'user',$4,$5)")
        .bind(community_id)
        .bind(user_id)
        .bind(kind)
        .bind(target.to_string())
        .bind(reason)
        .execute(&mut *tx)
        .await?;
    let v = sqlx::query_as(&format!("{S_SQL} WHERE s.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(v)
}

pub async fn revoke_sanction(
    db: &Db,
    user_id: Uuid,
    id: i64,
    reason: Option<&str>,
) -> Result<(), ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let s: Option<(Uuid, Uuid, Option<Uuid>)> = sqlx::query_as("SELECT user_id, community_id, created_by FROM user_sanctions WHERE id = $1 AND community_id IS NOT NULL")
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
    let (target, community_id, _) = s.ok_or(ServiceError::NotFound)?;
    let actor = staff_ctx(&mut tx, user_id, community_id, true).await?;
    // Thu hồi cần đúng quyền như khi áp dụng (không tự gỡ án của mình; staff cấp thấp không gỡ án do cấp cao).
    let trole: Option<String> =
        sqlx::query_scalar("SELECT role FROM memberships WHERE community_id=$1 AND user_id=$2")
            .bind(community_id)
            .bind(target)
            .fetch_optional(&mut *tx)
            .await?;
    let trole = match trole.as_deref() {
        Some("admin") => CommunityRole::Admin,
        Some("moderator") => CommunityRole::Moderator,
        Some("expert") => CommunityRole::Expert,
        _ => CommunityRole::Member,
    };
    if target == user_id || !can_sanction(&actor, trole) {
        return Err(ServiceError::Forbidden);
    }
    let reason = require_reason(reason)?;
    let n = sqlx::query(
        "UPDATE user_sanctions SET revoked_at = now() WHERE id = $1 AND revoked_at IS NULL",
    )
    .bind(id)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n != 1 {
        return Err(ServiceError::Conflict("Án đã được thu hồi"));
    }
    sqlx::query("INSERT INTO modlog(community_id, actor_id, kind, target_kind, target_id, reason, is_revert) VALUES ($1,$2,'unsanction','user',$3,$4,true)")
        .bind(community_id)
        .bind(user_id)
        .bind(target.to_string())
        .bind(reason)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(())
}

pub async fn list_sanctions(
    db: &Db,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<Vec<SanctionView>, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    staff_ctx(&mut tx, user_id, community_id, false).await?;
    let v = sqlx::query_as(&format!(
        "{S_SQL} WHERE s.community_id = $1 ORDER BY s.id DESC LIMIT 200"
    ))
    .bind(community_id)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(v)
}

// -------------------------------------------------------------- modlog ----

#[derive(Debug, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ModlogEntry {
    pub id: i64,
    /// None = hệ thống (tự động ẩn).
    pub actor_name: Option<String>,
    pub kind: String,
    pub target_kind: String,
    pub target_id: String,
    pub reason: String,
    pub is_revert: bool,
    pub created_at: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct ModlogPage {
    pub items: Vec<ModlogEntry>,
    pub next_before: Option<i64>,
}

pub async fn modlog_list(
    db: &Db,
    user_id: Uuid,
    community_id: Uuid,
    before: Option<i64>,
    limit: i64,
) -> Result<ModlogPage, ServiceError> {
    let limit = limit.clamp(1, 100);
    let mut tx = db.begin_as(user_id).await?;
    staff_ctx(&mut tx, user_id, community_id, false).await?;
    let mut items: Vec<ModlogEntry> = sqlx::query_as(
        "SELECT m.id, u.display_name AS actor_name, m.kind, m.target_kind, m.target_id, m.reason, m.is_revert, m.created_at::text AS created_at
         FROM modlog m LEFT JOIN users u ON u.id = m.actor_id
         WHERE m.community_id = $1 AND ($2::bigint IS NULL OR m.id < $2) ORDER BY m.id DESC LIMIT $3",
    )
    .bind(community_id)
    .bind(before)
    .bind(limit + 1)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    let next_before = if items.len() as i64 > limit {
        items.truncate(limit as usize);
        items.last().map(|m| m.id)
    } else {
        None
    };
    Ok(ModlogPage { items, next_before })
}

// ------------------------------------------------------------- cài đặt ----

#[derive(Debug, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct ModerationSettings {
    pub pre_moderation: bool,
    pub newcomer_premod_posts: i32,
}

/// Chỉ Admin của community. Ghi modlog `setting_change`.
pub async fn update_settings(
    db: &Db,
    user_id: Uuid,
    community_id: Uuid,
    pre_moderation: bool,
    newcomer: i32,
) -> Result<ModerationSettings, ServiceError> {
    if !(0..=50).contains(&newcomer) {
        return Err(ServiceError::Invalid(
            "newcomer_premod_posts phải từ 0 đến 50",
        ));
    }
    let mut tx = db.begin_as(user_id).await?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    if !can(
        &actor,
        Action::Read,
        &Target {
            status: ContentStatus::Open,
            is_author: false,
        },
    ) {
        return Err(ServiceError::NotFound);
    }
    if !can(
        &actor,
        Action::Administer,
        &Target {
            status: ContentStatus::Open,
            is_author: false,
        },
    ) {
        return Err(ServiceError::Forbidden);
    }
    let v: ModerationSettings = sqlx::query_as("UPDATE communities SET pre_moderation = $2, newcomer_premod_posts = $3 WHERE id = $1 RETURNING pre_moderation, newcomer_premod_posts")
        .bind(community_id)
        .bind(pre_moderation)
        .bind(newcomer)
        .fetch_one(&mut *tx)
        .await?;
    modlog(
        &mut tx,
        community_id,
        user_id,
        "setting_change",
        "community",
        community_id,
        &format!("pre_moderation={pre_moderation}, newcomer_premod_posts={newcomer}"),
    )
    .await?;
    tx.commit().await?;
    Ok(v)
}

pub async fn get_settings(
    db: &Db,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<ModerationSettings, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    staff_ctx(&mut tx, user_id, community_id, false).await?;
    let v = sqlx::query_as(
        "SELECT pre_moderation, newcomer_premod_posts FROM communities WHERE id = $1",
    )
    .bind(community_id)
    .fetch_one(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(v)
}
