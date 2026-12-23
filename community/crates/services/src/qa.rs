//! Q&A: câu hỏi (tạo, đọc, danh sách phân trang, sửa, xóa mềm, lịch sử sửa).
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use domain::policy::{Action, ContentStatus, Target, can};
use serde::Serialize;
use sha2::{Digest, Sha256};
use store::{Db, outbox};
use uuid::Uuid;

use crate::common::*;

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    /// Gộp "không tồn tại" và "không có quyền xem".
    #[error("not found")]
    NotFound,
    /// Đã thấy được đối tượng nhưng không đủ quyền thực hiện.
    #[error("forbidden")]
    Forbidden,
    #[error("invalid: {0}")]
    Invalid(&'static str),
    #[error("conflict: {0}")]
    Conflict(&'static str),
    #[error("idempotency key reused with a different request")]
    IdempotencyMismatch,
    #[error("request with this idempotency key is in progress")]
    IdempotencyInFlight,
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
    #[error("store: {0}")]
    Store(#[from] store::StoreError),
}

#[derive(Debug, Clone, Serialize, serde::Deserialize, utoipa::ToSchema)]
pub struct TagView {
    pub slug: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct QuestionView {
    pub id: Uuid,
    pub community_id: Uuid,
    pub author_id: Uuid,
    pub author_name: String,
    pub title: String,
    /// HTML đã sanitize ở server.
    pub body_html: String,
    pub status: String,
    pub score: i32,
    pub answer_count: i32,
    pub accepted_answer_id: Option<Uuid>,
    #[schema(value_type = Vec<TagView>)]
    pub tags: sqlx::types::Json<Vec<TagView>>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct QuestionSummary {
    pub id: Uuid,
    pub author_id: Uuid,
    pub author_name: String,
    pub title: String,
    pub status: String,
    pub score: i32,
    pub answer_count: i32,
    pub has_accepted_answer: bool,
    #[schema(value_type = Vec<TagView>)]
    pub tags: sqlx::types::Json<Vec<TagView>>,
    pub last_activity_at: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct QuestionPage {
    pub items: Vec<QuestionSummary>,
    /// Chuỗi mờ; truyền lại làm `cursor` để lấy trang kế. `null` nếu hết.
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct RevisionView {
    pub id: i64,
    pub editor_id: Uuid,
    pub editor_name: String,
    pub title: Option<String>,
    pub body_md: String,
    pub created_at: String,
}

/// Kết quả tạo: `replayed` = trả lại phản hồi đã lưu cho cùng Idempotency-Key.
pub struct Created {
    pub view: serde_json::Value,
    pub replayed: bool,
}

pub fn request_hash(parts: &[&str]) -> Vec<u8> {
    let mut h = Sha256::new();
    for p in parts {
        h.update((p.len() as u64).to_be_bytes());
        h.update(p.as_bytes());
    }
    h.finalize().to_vec()
}

const Q_VIEW_SQL: &str = "SELECT q.id, q.community_id, q.author_id, u.display_name AS author_name, q.title, q.body_html, q.status,
    q.score, q.answer_count, q.accepted_answer_id, COALESCE((SELECT json_agg(json_build_object('slug', t.slug, 'name', t.name) ORDER BY t.slug) FROM question_tags qt JOIN tags t ON t.id = qt.tag_id WHERE qt.question_id = q.id), '[]'::json) AS tags, q.created_at::text AS created_at, q.updated_at::text AS updated_at
    FROM questions q JOIN users u ON u.id = q.author_id";

pub async fn create_question(
    db: &Db,
    user_id: Uuid,
    community_id: Uuid,
    title: &str,
    body_md: &str,
    tags: &[String],
    idempotency_key: Option<&str>,
) -> Result<Created, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    let target = Target {
        status: ContentStatus::Open,
        is_author: true,
    };
    if !can(&actor, Action::Read, &target) {
        return Err(ServiceError::NotFound);
    }
    if !can(&actor, Action::Create, &target) {
        return Err(ServiceError::Forbidden);
    }
    let title = check_title(title)?;
    check_body(body_md, 1)?;
    if let Some(key) = idempotency_key {
        let hash = request_hash(&[
            "create_question",
            &community_id.to_string(),
            title,
            body_md,
            &tags.join(","),
        ]);
        if let Begin::Replay(v) = idem_begin(&mut tx, user_id, key, &hash).await? {
            return Ok(Created {
                view: v,
                replayed: true,
            });
        }
    }
    let id = Uuid::now_v7();
    let html =
        crate::attachments::render(&mut tx, user_id, community_id, "question", id, body_md).await?;
    let pending =
        crate::moderation::needs_premod(&mut tx, &actor, community_id, user_id, None).await?;
    sqlx::query("INSERT INTO questions(id,community_id,author_id,title,body_md,body_html,status) VALUES ($1,$2,$3,$4,$5,$6,$7)")
        .bind(id)
        .bind(community_id)
        .bind(user_id)
        .bind(title)
        .bind(body_md)
        .bind(&html)
        .bind(if pending { "pending" } else { "open" })
        .execute(&mut *tx)
        .await?;
    set_tags(&mut tx, id, community_id, tags).await?;
    sqlx::query("INSERT INTO content_revisions(question_id, editor_id, title, body_md) VALUES ($1,$2,$3,$4)")
        .bind(id)
        .bind(user_id)
        .bind(title)
        .bind(body_md)
        .execute(&mut *tx)
        .await?;
    if pending {
        // Chờ duyệt: chưa phát sự kiện (thông báo/theo dõi chỉ chạy cho nội dung công khai); phát lúc được duyệt.
        crate::moderation::submit_premod(
            &mut tx,
            community_id,
            crate::moderation::Kind::Question,
            id,
        )
        .await?;
    } else {
        outbox::enqueue(&mut tx, "question.created", &serde_json::json!({ "question_id": id, "community_id": community_id, "author_id": user_id })).await?;
    }
    let view: QuestionView = sqlx::query_as(&format!("{Q_VIEW_SQL} WHERE q.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let view = serde_json::to_value(view).map_err(|_| ServiceError::Invalid("serialize"))?;
    if let Some(key) = idempotency_key {
        idem_finish(&mut tx, user_id, key, &view).await?;
    }
    tx.commit().await?;
    Ok(Created {
        view,
        replayed: false,
    })
}

/// Nạp câu hỏi + kiểm quyền đọc; trả (view, community_id, trạng thái, is_author).
async fn load_visible(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    id: Uuid,
) -> Result<(QuestionView, domain::policy::Actor, Target), ServiceError> {
    // RLS đã loại câu hỏi của community không thuộc về user ⇒ None ⇒ 404.
    let view: QuestionView = sqlx::query_as(&format!("{Q_VIEW_SQL} WHERE q.id = $1"))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(ServiceError::NotFound)?;
    let actor = actor_for(tx, user_id, view.community_id).await?;
    let target = Target {
        status: status_of(&view.status),
        is_author: view.author_id == user_id,
    };
    if !can(&actor, Action::Read, &target) {
        return Err(ServiceError::NotFound);
    }
    Ok((view, actor, target))
}

/// Lỗi `NotFound` nếu người dùng không xem được nội dung này (dùng khi tải tệp đính kèm).
pub(crate) async fn check_readable(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    id: Uuid,
) -> Result<(), ServiceError> {
    load_visible(tx, user_id, id).await?;
    Ok(())
}

pub async fn get_question(db: &Db, user_id: Uuid, id: Uuid) -> Result<QuestionView, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let (view, _, _) = load_visible(&mut tx, user_id, id).await?;
    tx.rollback().await?;
    Ok(view)
}

pub(crate) fn encode_cursor(ts: &str, id: Uuid) -> String {
    URL_SAFE_NO_PAD.encode(format!("{ts}|{id}"))
}

pub(crate) fn decode_cursor(c: &str) -> Result<(String, Uuid), ServiceError> {
    let bad = || ServiceError::Invalid("cursor không hợp lệ");
    let raw =
        String::from_utf8(URL_SAFE_NO_PAD.decode(c).map_err(|_| bad())?).map_err(|_| bad())?;
    let (ts, id) = raw.split_once('|').ok_or_else(bad)?;
    // Chỉ chấp nhận ký tự của timestamp để chặn rác (giá trị vẫn được bind tham số hóa).
    if ts.len() > 40
        || !ts
            .chars()
            .all(|c| c.is_ascii_digit() || "-: .+".contains(c))
    {
        return Err(bad());
    }
    Ok((ts.to_string(), id.parse().map_err(|_| bad())?))
}

pub const PAGE_DEFAULT: i64 = 20;
pub const PAGE_MAX: i64 = 50;

/// Danh sách câu hỏi mới hoạt động nhất (keyset trên (last_activity_at, id), dùng `questions_list_idx`).
pub async fn list_questions(
    db: &Db,
    user_id: Uuid,
    community_id: Uuid,
    cursor: Option<&str>,
    limit: Option<i64>,
    tag: Option<&str>,
) -> Result<QuestionPage, ServiceError> {
    let limit = limit.unwrap_or(PAGE_DEFAULT).clamp(1, PAGE_MAX);
    let cur = cursor.map(decode_cursor).transpose()?;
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
    let (ts, cid) = match &cur {
        Some((t, i)) => (Some(t.as_str()), Some(*i)),
        None => (None, None),
    };
    let mut rows: Vec<(QuestionSummary, String)> = sqlx::query_as::<_, QuestionSummary>(
        "SELECT q.id, q.author_id, u.display_name AS author_name, q.title, q.status, q.score, q.answer_count,
                (q.accepted_answer_id IS NOT NULL) AS has_accepted_answer, COALESCE((SELECT json_agg(json_build_object('slug', t.slug, 'name', t.name) ORDER BY t.slug) FROM question_tags qt JOIN tags t ON t.id = qt.tag_id WHERE qt.question_id = q.id), '[]'::json) AS tags, q.last_activity_at::text AS last_activity_at, q.created_at::text AS created_at
         FROM questions q JOIN users u ON u.id = q.author_id
         WHERE q.community_id = $1 AND q.status IN ('open','closed')
           AND ($2::text IS NULL OR (q.last_activity_at, q.id) < ($2::text::timestamptz, $3::uuid))
           AND ($5::text IS NULL OR EXISTS (SELECT 1 FROM question_tags qt JOIN tags t ON t.id = qt.tag_id WHERE qt.question_id = q.id AND t.slug = $5))
         ORDER BY q.last_activity_at DESC, q.id DESC LIMIT $4",
    )
    .bind(community_id)
    .bind(ts)
    .bind(cid)
    .bind(limit + 1)
    .bind(tag)
    .fetch_all(&mut *tx)
    .await?
    .into_iter()
    .map(|s| {
        let key = s.last_activity_at.clone();
        (s, key)
    })
    .collect();
    tx.rollback().await?;
    let next_cursor = if rows.len() as i64 > limit {
        rows.truncate(limit as usize);
        rows.last().map(|(s, ts)| encode_cursor(ts, s.id))
    } else {
        None
    };
    Ok(QuestionPage {
        items: rows.into_iter().map(|(s, _)| s).collect(),
        next_cursor,
    })
}

pub async fn update_question(
    db: &Db,
    user_id: Uuid,
    id: Uuid,
    title: Option<&str>,
    body_md: Option<&str>,
    tags: Option<&[String]>,
) -> Result<QuestionView, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let (view, actor, target) = load_visible(&mut tx, user_id, id).await?;
    let staff_edit = authorize_edit(&actor, &target)?;
    if title.is_none() && body_md.is_none() && tags.is_none() {
        return Err(ServiceError::Invalid("Không có gì để cập nhật"));
    }
    let (old_title, old_body): (String, String) =
        sqlx::query_as("SELECT title, body_md FROM questions WHERE id=$1")
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
    let new_title = match title {
        Some(t) => check_title(t)?.to_string(),
        None => old_title.clone(),
    };
    let new_body = body_md
        .map(str::to_string)
        .unwrap_or_else(|| old_body.clone());
    check_body(&new_body, 1)?;
    if let Some(t) = tags {
        let current: Vec<&str> = view.tags.0.iter().map(|x| x.slug.as_str()).collect();
        let mut want: Vec<&str> = t.iter().map(String::as_str).collect();
        want.sort_unstable();
        want.dedup();
        if want != current {
            set_tags(&mut tx, id, view.community_id, t).await?;
            sqlx::query("UPDATE questions SET updated_at=now() WHERE id=$1")
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
    }
    if new_title == old_title && new_body == old_body {
        let out: QuestionView = sqlx::query_as(&format!("{Q_VIEW_SQL} WHERE q.id = $1"))
            .bind(id)
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        return Ok(out); // nội dung không đổi ⇒ không tạo revision
    }
    let html = crate::attachments::rerender(
        &mut tx,
        user_id,
        view.community_id,
        "question",
        id,
        &new_body,
    )
    .await?;
    // Điều kiện trạng thái quan sát được ngăn đua với thao tác khác (đóng/xóa) giữa lúc kiểm tra và ghi.
    let n = sqlx::query("UPDATE questions SET title=$2, body_md=$3, body_html=$4, updated_at=now() WHERE id=$1 AND status=$5")
        .bind(id)
        .bind(&new_title)
        .bind(&new_body)
        .bind(&html)
        .bind(&view.status)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if n != 1 {
        return Err(ServiceError::Conflict(
            "Nội dung vừa thay đổi, vui lòng tải lại",
        ));
    }
    sqlx::query("INSERT INTO content_revisions(question_id, editor_id, title, body_md) VALUES ($1,$2,$3,$4)")
        .bind(id)
        .bind(user_id)
        .bind(&new_title)
        .bind(&new_body)
        .execute(&mut *tx)
        .await?;
    let _ = staff_edit; // sửa của staff được lưu vết qua revision.editor_id; modlog dành cho thao tác kiểm duyệt (xóa/ẩn/đóng)
    let out: QuestionView = sqlx::query_as(&format!("{Q_VIEW_SQL} WHERE q.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(out)
}

pub async fn delete_question(
    db: &Db,
    user_id: Uuid,
    id: Uuid,
    reason: Option<&str>,
) -> Result<(), ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let (view, actor, target) = load_visible(&mut tx, user_id, id).await?;
    let staff = authorize_delete(&actor, &target, view.answer_count > 0)?;
    let reason = if staff {
        Some(require_reason(reason)?)
    } else {
        None
    };
    if matches!(target.status, ContentStatus::Deleted) {
        return Ok(()); // đã xóa: idempotent, không ghi modlog lần 2
    }
    let n = sqlx::query("UPDATE questions SET status='deleted', updated_at=now() WHERE id=$1 AND status=$2 AND status <> 'deleted'")
        .bind(id)
        .bind(&view.status)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if n != 1 {
        return Err(ServiceError::Conflict(
            "Nội dung vừa thay đổi, vui lòng tải lại",
        ));
    }
    if let Some(r) = reason {
        modlog(
            &mut tx,
            view.community_id,
            user_id,
            "remove",
            "question",
            id,
            r,
        )
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn question_revisions(
    db: &Db,
    user_id: Uuid,
    id: Uuid,
) -> Result<Vec<RevisionView>, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    load_visible(&mut tx, user_id, id).await?;
    let rows = sqlx::query_as::<_, RevisionView>(
        "SELECT r.id, r.editor_id, u.display_name AS editor_name, r.title, r.body_md, r.created_at::text AS created_at
         FROM content_revisions r JOIN users u ON u.id = r.editor_id WHERE r.question_id = $1 AND r.state = 'applied' ORDER BY r.id",
    )
    .bind(id)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(rows)
}

pub const MAX_TAGS: usize = 5;

/// Thay toàn bộ tag của câu hỏi. Mọi slug phải thuộc danh sách tag của community (không tạo tự do).
pub async fn set_tags(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    question_id: Uuid,
    community_id: Uuid,
    slugs: &[String],
) -> Result<(), ServiceError> {
    let mut slugs: Vec<&str> = slugs.iter().map(|s| s.trim()).collect();
    slugs.sort_unstable();
    slugs.dedup();
    if slugs.len() > MAX_TAGS {
        return Err(ServiceError::Invalid("Tối đa 5 tag cho mỗi câu hỏi"));
    }
    let ids: Vec<Uuid> =
        sqlx::query_scalar("SELECT id FROM tags WHERE community_id = $1 AND slug = ANY($2)")
            .bind(community_id)
            .bind(&slugs)
            .fetch_all(&mut **tx)
            .await?;
    if ids.len() != slugs.len() {
        return Err(ServiceError::Invalid(
            "Có tag không nằm trong danh sách của cộng đồng",
        ));
    }
    sqlx::query("DELETE FROM question_tags WHERE question_id = $1")
        .bind(question_id)
        .execute(&mut **tx)
        .await?;
    sqlx::query("INSERT INTO question_tags(question_id, tag_id) SELECT $1, UNNEST($2::uuid[])")
        .bind(question_id)
        .bind(&ids)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
