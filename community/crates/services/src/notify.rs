//! Thông báo: outbox → worker → bảng `notifications`; mức theo dõi; mention; đọc lại có kiểm quyền.
//!
//! Bất biến:
//! * Worker chạy bằng role BYPASSRLS nên MỌI quyết định "ai được nhận" nằm ở đây, tường minh (`eligible_users`).
//! * Idempotent: `notifications_event_uq (event_id, user_id)` + collapse chỉ cập nhật khi `event_id` mới hơn.
//! * Quyền được kiểm hai lần: lúc tạo (worker) và lúc đọc (`list`, `unread_count`).
use serde::Serialize;
use sqlx::{PgPool, Postgres, Transaction};
use std::collections::{HashMap, HashSet};
use store::{Db, outbox, outbox::OutboxEvent};
use uuid::Uuid;

use crate::{qa::ServiceError, search::ELIGIBLE_SQL};

const MAX_MENTIONS: usize = 5;

// ---------------------------------------------------------------- worker ----

/// Ưu tiên khi một người đủ điều kiện nhận nhiều loại từ cùng một sự kiện: chỉ nhận MỘT thông báo, loại mạnh nhất.
#[derive(Debug, Clone)]
struct Cand {
    prio: u8,
    ntype: &'static str,
    collapse: Option<String>,
    /// Tin chat đã nhắc tên (chỉ với thông báo chat).
    chat_msg: Option<i64>,
}

#[derive(Default)]
struct Cands(HashMap<Uuid, Cand>);
impl Cands {
    fn add(&mut self, user: Uuid, prio: u8, ntype: &'static str, collapse: Option<String>) {
        if self.0.get(&user).is_none_or(|c| c.prio < prio) {
            self.0.insert(
                user,
                Cand {
                    prio,
                    ntype,
                    collapse,
                    chat_msg: None,
                },
            );
        }
    }
}

/// Lấy các `(user:UUID)` trong Markdown (cú pháp `@[Tên](user:UUID)` do giao diện chèn). Tối đa MAX_MENTIONS, không trùng.
pub fn parse_mentions(md: &str) -> Vec<Uuid> {
    let mut out: Vec<Uuid> = Vec::new();
    let mut rest = md;
    while let Some(i) = rest.find("](user:") {
        let after = &rest[i + 7..];
        if let Some(id) = after.get(..36).and_then(|s| Uuid::parse_str(s).ok())
            && after.get(36..37) == Some(")")
            && !out.contains(&id)
        {
            out.push(id);
            if out.len() == MAX_MENTIONS {
                break;
            }
        }
        rest = after;
    }
    out
}

/// Xử lý tối đa `limit` sự kiện. `pool` PHẢI là role worker (BYPASSRLS, `assert_role_safe(true)`).
pub async fn process_batch(pool: &PgPool, limit: i64) -> Result<outbox::Batch, sqlx::Error> {
    outbox::dispatch_batch(pool, limit, |ev: OutboxEvent| async move {
        handle(pool, &ev).await.map_err(|e| e.to_string())
    })
    .await
}

fn uid(p: &serde_json::Value, k: &str) -> Option<Uuid> {
    p.get(k)?.as_str().and_then(|s| Uuid::parse_str(s).ok())
}

async fn handle(pool: &PgPool, ev: &OutboxEvent) -> Result<(), sqlx::Error> {
    let p = &ev.payload;
    if ev.event_type == "moderation.action" {
        return handle_moderation(pool, ev).await;
    }
    if ev.event_type == "chat.message.created" {
        return handle_chat_mention(pool, ev).await;
    }
    if ev.event_type == "attachment.blocked" {
        return handle_blocked_file(pool, ev).await;
    }
    let known = [
        "question.created",
        "answer.created",
        "comment.created",
        "answer.accepted",
        "topic.created",
        "post.created",
    ];
    if !known.contains(&ev.event_type.as_str()) {
        return Ok(());
    }
    // Payload hỏng không thể sửa bằng thử lại ⇒ ghi log và coi là xong (không chặn hàng đợi).
    let Some(community_id) = uid(p, "community_id") else {
        tracing::error!(id = ev.id, "outbox payload thiếu community_id");
        return Ok(());
    };
    let actor = uid(p, "author_id").or_else(|| uid(p, "actor_id"));
    let Some(actor) = actor else {
        tracing::error!(id = ev.id, "outbox payload thiếu tác nhân");
        return Ok(());
    };
    let mut c = Cands::default();
    let (object_kind, object_id): (&'static str, Uuid);

    match ev.event_type.as_str() {
        "question.created" => {
            let Some(qid) = uid(p, "question_id") else {
                return Ok(());
            };
            let Some((st, body)) = one_status(pool, "questions", "body_md", qid).await? else {
                return Ok(());
            };
            if st != "open" {
                return Ok(());
            }
            (object_kind, object_id) = ("question", qid);
            let tags: Vec<Uuid> =
                sqlx::query_scalar("SELECT tag_id FROM question_tags WHERE question_id = $1")
                    .bind(qid)
                    .fetch_all(pool)
                    .await?;
            for u in watchers(pool, "community", &[community_id]).await? {
                c.add(u, 1, "new_question", None);
            }
            for u in watchers(pool, "tag", &tags).await? {
                c.add(u, 1, "new_question", None);
            }
            for u in parse_mentions(&body) {
                c.add(u, 5, "mention", None);
            }
        }
        "answer.created" => {
            let (Some(aid), Some(qid)) = (uid(p, "answer_id"), uid(p, "question_id")) else {
                return Ok(());
            };
            let Some((st, body)) = one_status(pool, "answers", "body_md", aid).await? else {
                return Ok(());
            };
            let Some((qst, _)) = one_status(pool, "questions", "title", qid).await? else {
                return Ok(());
            };
            if st != "visible" || !matches!(qst.as_str(), "open" | "closed") {
                return Ok(());
            }
            (object_kind, object_id) = ("question", qid);
            let qa: Option<Uuid> =
                sqlx::query_scalar("SELECT author_id FROM questions WHERE id=$1")
                    .bind(qid)
                    .fetch_optional(pool)
                    .await?;
            if let Some(qa) = qa {
                c.add(qa, 3, "answer", Some(format!("q:{qid}:answer")));
            }
            for u in watchers(pool, "question", &[qid]).await? {
                c.add(u, 1, "watched", Some(format!("q:{qid}:watched")));
            }
            for u in parse_mentions(&body) {
                c.add(u, 5, "mention", None);
            }
        }
        "comment.created" => {
            let Some(cid) = uid(p, "comment_id") else {
                return Ok(());
            };
            let row: Option<(String, String, Option<Uuid>, Option<Uuid>)> = sqlx::query_as(
                "SELECT c.status, c.body, c.question_id, c.answer_id FROM comments c WHERE c.id=$1",
            )
            .bind(cid)
            .fetch_optional(pool)
            .await?;
            let Some((st, body, cq, ca)) = row else {
                return Ok(());
            };
            // (câu hỏi, tác giả của thứ được bình luận)
            let target: Option<(Uuid, Uuid, Uuid)> = if let Some(q) = cq {
                sqlx::query_as("SELECT id, author_id, id FROM questions WHERE id=$1 AND status IN ('open','closed')")
                    .bind(q)
                    .fetch_optional(pool)
                    .await?
            } else if let Some(a) = ca {
                sqlx::query_as(
                    "SELECT q.id, a.author_id, a.id FROM answers a JOIN questions q ON q.id=a.question_id
                     WHERE a.id=$1 AND a.status='visible' AND q.status IN ('open','closed')",
                )
                .bind(a)
                .fetch_optional(pool)
                .await?
            } else {
                None
            };
            let Some((qid, owner, parent)) = target else {
                return Ok(());
            };
            if st != "visible" {
                return Ok(());
            }
            (object_kind, object_id) = ("question", qid);
            c.add(owner, 3, "comment", Some(format!("cm:{parent}")));
            for u in watchers(pool, "question", &[qid]).await? {
                c.add(u, 1, "watched", Some(format!("q:{qid}:watched")));
            }
            for u in parse_mentions(&body) {
                c.add(u, 5, "mention", None);
            }
        }
        "answer.accepted" => {
            let (Some(qid), Some(owner)) = (uid(p, "question_id"), uid(p, "answer_author_id"))
            else {
                return Ok(());
            };
            let Some((qst, _)) = one_status(pool, "questions", "title", qid).await? else {
                return Ok(());
            };
            if !matches!(qst.as_str(), "open" | "closed") {
                return Ok(());
            }
            (object_kind, object_id) = ("question", qid);
            c.add(owner, 4, "accepted", None);
        }
        "topic.created" => {
            let Some(tid) = uid(p, "topic_id") else {
                return Ok(());
            };
            let Some((st, _)) = one_status(pool, "topics", "title", tid).await? else {
                return Ok(());
            };
            if st != "open" {
                return Ok(());
            }
            (object_kind, object_id) = ("topic", tid);
            for u in watchers(pool, "community", &[community_id]).await? {
                c.add(u, 1, "new_topic", None);
            }
            let body: Option<String> =
                sqlx::query_scalar("SELECT body_md FROM posts WHERE topic_id=$1 AND post_number=1")
                    .bind(tid)
                    .fetch_optional(pool)
                    .await?;
            for u in parse_mentions(&body.unwrap_or_default()) {
                c.add(u, 5, "mention", None);
            }
        }
        "post.created" => {
            let (Some(pid), Some(tid)) = (uid(p, "post_id"), uid(p, "topic_id")) else {
                return Ok(());
            };
            let Some((st, body)) = one_status(pool, "posts", "body_md", pid).await? else {
                return Ok(());
            };
            let Some((tst, _)) = one_status(pool, "topics", "title", tid).await? else {
                return Ok(());
            };
            if st != "visible" || !matches!(tst.as_str(), "open" | "closed") {
                return Ok(());
            }
            (object_kind, object_id) = ("topic", tid);
            let col = Some(format!("t:{tid}"));
            let ta: Option<Uuid> = sqlx::query_scalar("SELECT author_id FROM topics WHERE id=$1")
                .bind(tid)
                .fetch_optional(pool)
                .await?;
            if let Some(ta) = ta {
                c.add(ta, 2, "topic_reply", col.clone());
            }
            if let Some(n) = p.get("reply_to_post_number").and_then(|v| v.as_i64()) {
                let ra: Option<Uuid> = sqlx::query_scalar(
                    "SELECT author_id FROM posts WHERE topic_id=$1 AND post_number=$2 AND status='visible'",
                )
                .bind(tid)
                .bind(n as i32)
                .fetch_optional(pool)
                .await?;
                if let Some(ra) = ra {
                    c.add(ra, 3, "post_reply", col.clone());
                }
            }
            for u in watchers(pool, "topic", &[tid]).await? {
                c.add(u, 1, "watched", col.clone());
            }
            for u in parse_mentions(&body) {
                c.add(u, 5, "mention", None);
            }
        }
        _ => return Ok(()),
    }

    c.0.remove(&actor); // không tự thông báo cho chính mình
    if c.0.is_empty() {
        return Ok(());
    }
    let ids: Vec<Uuid> = c.0.keys().copied().collect();
    let ok: HashSet<Uuid> = eligible_users(pool, community_id, object_id, &ids)
        .await?
        .into_iter()
        .collect();
    for (user, cand) in c.0 {
        if !ok.contains(&user) {
            continue;
        }
        deliver(
            pool,
            ev.id,
            user,
            community_id,
            Some(actor),
            object_kind,
            object_id,
            &cand,
        )
        .await?;
    }
    Ok(())
}

/// Hành động của mod/hệ thống lên nội dung ⇒ báo tác giả. Không lộ danh tính điều hành viên; không bị `muted` chặn
/// (đây là thông tin về nội dung của chính họ), nhưng vẫn cần là thành viên hợp lệ.
async fn handle_moderation(pool: &PgPool, ev: &OutboxEvent) -> Result<(), sqlx::Error> {
    let p = &ev.payload;
    let (Some(community_id), Some(author), Some(object_id)) = (
        uid(p, "community_id"),
        uid(p, "target_author_id"),
        uid(p, "object_id"),
    ) else {
        tracing::error!(id = ev.id, "moderation.action thiếu trường");
        return Ok(());
    };
    let object_kind = match p.get("object_kind").and_then(|v| v.as_str()) {
        Some("topic") => "topic",
        Some("question") => "question",
        Some("chat_topic") => "chat_topic",
        _ => return Ok(()),
    };
    let ntype: &'static str = match p.get("action").and_then(|v| v.as_str()) {
        Some("hide") => "moderated_hide",
        Some("remove") => "moderated_remove",
        Some("restore") => "moderated_restore",
        Some("approve") => "moderated_approve",
        Some("reject") => "moderated_reject",
        _ => return Ok(()),
    };
    if is_member(pool, community_id, author).await? {
        let c = Cand {
            prio: 9,
            ntype,
            collapse: None,
            chat_msg: None,
        };
        deliver(
            pool,
            ev.id,
            author,
            community_id,
            None,
            object_kind,
            object_id,
            &c,
        )
        .await?;
    }
    Ok(())
}

/// Thành viên còn hạn, tài khoản hoạt động, không bị đình chỉ. Không xét tắt tiếng.
async fn is_member(pool: &PgPool, community_id: Uuid, user: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar::<_, bool>(
        "SELECT EXISTS (SELECT 1 FROM memberships m JOIN users u ON u.id = m.user_id AND u.status = 'active'
         WHERE m.community_id = $1 AND m.user_id = $2 AND (m.valid_to IS NULL OR m.valid_to > now())
           AND NOT EXISTS (SELECT 1 FROM user_sanctions s WHERE s.user_id = m.user_id AND s.kind = 'suspend' AND s.revoked_at IS NULL
                           AND (s.expires_at IS NULL OR s.expires_at > now()) AND (s.community_id IS NULL OR s.community_id = m.community_id)))",
    )
    .bind(community_id)
    .bind(user)
    .fetch_one(pool)
    .await
}

/// Tệp bị trình quét chặn ⇒ báo tác giả; nếu là virus thì báo cả người điều hành cộng đồng. Tệp chưa đăng thì không báo:
/// ô soạn đang hiện trạng thái, và bài chứa tệp đó không đăng được.
async fn handle_blocked_file(pool: &PgPool, ev: &OutboxEvent) -> Result<(), sqlx::Error> {
    let Some(id) = uid(&ev.payload, "attachment_id") else {
        tracing::error!(id = ev.id, "attachment.blocked thiếu attachment_id");
        return Ok(());
    };
    let row: Option<(Uuid, Uuid, String, String, Option<Uuid>)> = sqlx::query_as(
        "SELECT a.community_id, a.uploader_id, a.scan,
                CASE a.target_kind WHEN 'post' THEN 'topic' WHEN 'chat_message' THEN 'chat_topic' ELSE 'question' END,
                CASE a.target_kind
                  WHEN 'question' THEN a.target_id
                  WHEN 'answer' THEN (SELECT question_id FROM answers WHERE id = a.target_id)
                  WHEN 'post' THEN (SELECT topic_id FROM posts WHERE id = a.target_id)
                  WHEN 'chat_message' THEN (SELECT topic_id FROM chat_messages WHERE uid = a.target_id) END
         FROM attachments a WHERE a.id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?;
    let Some((community_id, author, scan, object_kind, Some(object_id))) = row else {
        return Ok(());
    };
    let mut to = vec![(author, "file_blocked")];
    if scan == "infected" {
        let staff: Vec<Uuid> = sqlx::query_scalar(
            "SELECT user_id FROM memberships WHERE community_id = $1 AND role IN ('moderator','admin') AND user_id <> $2",
        )
        .bind(community_id)
        .bind(author)
        .fetch_all(pool)
        .await?;
        to.extend(staff.into_iter().map(|u| (u, "file_infected")));
    }
    for (user, ntype) in to {
        if is_member(pool, community_id, user).await? {
            let c = Cand {
                prio: 9,
                ntype,
                collapse: None,
                chat_msg: None,
            };
            deliver(
                pool,
                ev.id,
                user,
                community_id,
                None,
                &object_kind,
                object_id,
                &c,
            )
            .await?;
        }
    }
    Ok(())
}

/// Tin chat mới (hoặc vừa được duyệt) nhắc tên ai ⇒ báo người đó, gộp theo topic. Tin chat không nhắc tên không tạo
/// thông báo nào (đã có số chưa đọc của chat).
async fn handle_chat_mention(pool: &PgPool, ev: &OutboxEvent) -> Result<(), sqlx::Error> {
    let Some(msg) = uid(&ev.payload, "uid") else {
        tracing::error!(id = ev.id, "chat.message.created thiếu uid");
        return Ok(());
    };
    let row: Option<(i64, Uuid, Uuid, Uuid, Uuid, String)> = sqlx::query_as(
        "SELECT id, community_id, channel_id, topic_id, author_id, body_md FROM chat_messages WHERE uid = $1 AND status = 'visible'",
    )
    .bind(msg)
    .fetch_optional(pool)
    .await?;
    let Some((id, community_id, channel, topic, author, body)) = row else {
        return Ok(());
    };
    let mut users = parse_mentions(&body);
    users.retain(|u| *u != author);
    if users.is_empty() {
        return Ok(());
    }
    let users = eligible_users(pool, community_id, topic, &users).await?;
    // Thêm điều kiện của chat: còn đọc được kênh (khớp visible_channels()), không tắt tiếng kênh/topic, chưa đọc tới tin này.
    let users: Vec<Uuid> = sqlx::query_scalar(
        "SELECT m.user_id FROM memberships m JOIN channels c ON c.id = $2 AND c.community_id = m.community_id
         WHERE m.community_id = $1 AND m.user_id = ANY($4)
           AND (NOT c.is_private OR m.role IN ('moderator','admin')
                OR EXISTS (SELECT 1 FROM channel_members cm WHERE cm.channel_id = c.id AND cm.user_id = m.user_id))
           AND NOT EXISTS (SELECT 1 FROM chat_channel_prefs p WHERE p.channel_id = c.id AND p.user_id = m.user_id AND p.muted)
           AND NOT EXISTS (SELECT 1 FROM chat_read_cursors r WHERE r.topic_id = $3 AND r.user_id = m.user_id
                           AND (r.muted OR r.last_read_message_id >= $5))",
    )
    .bind(community_id)
    .bind(channel)
    .bind(topic)
    .bind(&users)
    .bind(id)
    .fetch_all(pool)
    .await?;
    let c = Cand {
        prio: 5,
        ntype: "mention",
        collapse: Some(format!("ct:{topic}:mention")),
        chat_msg: Some(id),
    };
    for u in users {
        deliver(
            pool,
            ev.id,
            u,
            community_id,
            Some(author),
            "chat_topic",
            topic,
            &c,
        )
        .await?;
    }
    Ok(())
}

async fn one_status(
    pool: &PgPool,
    table: &str,
    col: &str,
    id: Uuid,
) -> Result<Option<(String, String)>, sqlx::Error> {
    // table/col là hằng của chính module này (không đến từ người dùng).
    sqlx::query_as(&format!(
        "SELECT status, {col}::text FROM {table} WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(pool)
    .await
}

async fn watchers(pool: &PgPool, kind: &str, ids: &[Uuid]) -> Result<Vec<Uuid>, sqlx::Error> {
    if ids.is_empty() {
        return Ok(vec![]);
    }
    sqlx::query_scalar(
        "SELECT DISTINCT user_id FROM watches WHERE level = 'watching' AND target_kind = $1 AND target_id = ANY($2)",
    )
    .bind(kind)
    .bind(ids)
    .fetch_all(pool)
    .await
}

/// Người nhận hợp lệ: thành viên còn hạn của community, tài khoản active, không bị suspend, và KHÔNG tắt tiếng
/// community / đối tượng (muted chặn mọi loại, kể cả mention — quy tắc đề xuất).
async fn eligible_users(
    pool: &PgPool,
    community_id: Uuid,
    object_id: Uuid,
    users: &[Uuid],
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT m.user_id FROM memberships m JOIN users u ON u.id = m.user_id AND u.status = 'active'
         WHERE m.community_id = $1 AND m.user_id = ANY($2) AND (m.valid_to IS NULL OR m.valid_to > now())
           AND NOT EXISTS (SELECT 1 FROM user_sanctions s WHERE s.user_id = m.user_id AND s.kind = 'suspend' AND s.revoked_at IS NULL
                           AND (s.expires_at IS NULL OR s.expires_at > now()) AND (s.community_id IS NULL OR s.community_id = m.community_id))
           AND NOT EXISTS (SELECT 1 FROM watches w WHERE w.user_id = m.user_id AND w.level = 'muted'
                           AND ((w.target_kind = 'community' AND w.target_id = $1) OR (w.target_kind IN ('question','topic') AND w.target_id = $3)))",
    )
    .bind(community_id)
    .bind(users)
    .bind(object_id)
    .fetch_all(pool)
    .await
}

#[allow(clippy::too_many_arguments)]
async fn deliver(
    pool: &PgPool,
    event_id: i64,
    user: Uuid,
    community_id: Uuid,
    actor: Option<Uuid>,
    object_kind: &str,
    object_id: Uuid,
    c: &Cand,
) -> Result<(), sqlx::Error> {
    // 1) Gộp vào thông báo chưa đọc cùng collapse_key — chỉ khi sự kiện MỚI hơn (chạy lại cùng sự kiện không đếm đôi).
    if let Some(key) = &c.collapse {
        let merged = sqlx::query(
            "UPDATE notifications SET count = count + 1, actor_id = $3, event_id = $4, type = $5, chat_message_id = $6, created_at = now()
             WHERE user_id = $1 AND collapse_key = $2 AND read_at IS NULL AND event_id < $4",
        )
        .bind(user)
        .bind(key)
        .bind(actor)
        .bind(event_id)
        .bind(c.ntype)
        .bind(c.chat_msg)
        .execute(pool)
        .await?
        .rows_affected();
        if merged > 0 {
            return Ok(());
        }
    }
    // 2) Tạo mới; trùng (đã xử lý sự kiện này, hoặc đã có bản gộp mới hơn) ⇒ bỏ qua.
    sqlx::query(
        "INSERT INTO notifications(user_id, community_id, type, actor_id, object_kind, object_id, collapse_key, event_id, chat_message_id)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) ON CONFLICT DO NOTHING",
    )
    .bind(user)
    .bind(community_id)
    .bind(c.ntype)
    .bind(actor)
    .bind(object_kind)
    .bind(object_id)
    .bind(&c.collapse)
    .bind(event_id)
    .bind(c.chat_msg)
    .execute(pool)
    .await?;
    Ok(())
}

// ------------------------------------------------------------------ đọc ----

#[derive(Debug, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct NotificationView {
    pub id: i64,
    /// answer | comment | accepted | mention | topic_reply | post_reply | watched | new_question | new_topic | moderated_* |
    /// file_blocked (tệp của mình bị chặn) | file_infected (cho người điều hành)
    #[sqlx(rename = "type")]
    #[serde(rename = "type")]
    pub kind: String,
    pub community_id: Uuid,
    pub actor_id: Option<Uuid>,
    pub actor_name: Option<String>,
    /// question | topic | chat_topic
    pub object_kind: String,
    pub object_id: Uuid,
    pub title: String,
    /// Số sự kiện đã gộp (≥ 1).
    pub count: i32,
    pub read: bool,
    pub created_at: String,
}

#[derive(Debug, Serialize, utoipa::ToSchema)]
pub struct NotificationPage {
    pub items: Vec<NotificationView>,
    pub unread_count: i64,
    /// Truyền vào `before` để lấy trang cũ hơn; None = hết.
    pub next_before: Option<i64>,
}

const N_FROM: &str = "FROM notifications n
    LEFT JOIN users a ON a.id = n.actor_id
    LEFT JOIN questions q ON n.object_kind = 'question' AND q.id = n.object_id
    LEFT JOIN topics t ON n.object_kind = 'topic' AND t.id = n.object_id
    LEFT JOIN chat_topics ct ON n.object_kind = 'chat_topic' AND ct.id = n.object_id";
/// Quyền kiểm LẠI lúc đọc: còn là thành viên hợp lệ, không bị suspend, và đối tượng vẫn đang công khai.
/// Topic chat: RLS chỉ cho thấy `ct` khi còn đọc được kênh.
const N_WHERE: &str = "n.user_id = $1 AND n.community_id = ANY($2)
    AND (starts_with(n.type, 'moderated_') OR starts_with(n.type, 'file_') OR (n.object_kind = 'question' AND q.status IN ('open','closed')) OR (n.object_kind = 'topic' AND t.status IN ('open','closed','archived'))
      OR (n.object_kind = 'chat_topic' AND ct.last_message_id > 0))";

async fn eligible(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(ELIGIBLE_SQL)
        .bind(user)
        .fetch_all(&mut **tx)
        .await
}

pub async fn list(
    db: &Db,
    user: Uuid,
    unread_only: bool,
    before: Option<i64>,
    limit: i64,
) -> Result<NotificationPage, ServiceError> {
    let limit = limit.clamp(1, 50);
    let mut tx = db.begin_as(user).await?;
    let ids = eligible(&mut tx, user).await?;
    let mut items: Vec<NotificationView> = sqlx::query_as(&format!(
        "SELECT n.id, n.type, n.community_id, a.id AS actor_id, a.display_name AS actor_name, n.object_kind, n.object_id,
                COALESCE(q.title, t.title, ct.title, '') AS title, n.count, (n.read_at IS NOT NULL) AS read, n.created_at::text AS created_at
         {N_FROM} WHERE {N_WHERE} AND (NOT $3 OR n.read_at IS NULL) AND ($4::bigint IS NULL OR n.id < $4)
         ORDER BY n.id DESC LIMIT $5"
    ))
    .bind(user)
    .bind(&ids)
    .bind(unread_only)
    .bind(before)
    .bind(limit + 1)
    .fetch_all(&mut *tx)
    .await?;
    let unread = unread_in(&mut tx, user, &ids).await?;
    tx.rollback().await?;
    let next_before = if items.len() as i64 > limit {
        items.truncate(limit as usize);
        items.last().map(|n| n.id)
    } else {
        None
    };
    Ok(NotificationPage {
        items,
        unread_count: unread,
        next_before,
    })
}

async fn unread_in(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    ids: &[Uuid],
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar(&format!(
        "SELECT count(*) {N_FROM} WHERE {N_WHERE} AND n.read_at IS NULL"
    ))
    .bind(user)
    .bind(ids)
    .fetch_one(&mut **tx)
    .await
}

pub async fn unread_count(db: &Db, user: Uuid) -> Result<i64, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let ids = eligible(&mut tx, user).await?;
    let n = unread_in(&mut tx, user, &ids).await?;
    tx.rollback().await?;
    Ok(n)
}

/// Đánh dấu đã đọc; của người khác ≡ không tồn tại. Idempotent.
pub async fn mark_read(db: &Db, user: Uuid, id: i64) -> Result<(), ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let found: Option<i64> = sqlx::query_scalar(
        "UPDATE notifications SET read_at = COALESCE(read_at, now()) WHERE id = $1 AND user_id = $2 RETURNING id",
    )
    .bind(id)
    .bind(user)
    .fetch_optional(&mut *tx)
    .await?;
    if found.is_none() {
        return Err(ServiceError::NotFound);
    }
    tx.commit().await?;
    Ok(())
}

pub async fn mark_all_read(db: &Db, user: Uuid) -> Result<u64, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let n = sqlx::query(
        "UPDATE notifications SET read_at = now() WHERE user_id = $1 AND read_at IS NULL",
    )
    .bind(user)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    tx.commit().await?;
    Ok(n)
}

// ------------------------------------------------------------ theo dõi ----

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchKind {
    Community,
    Question,
    Topic,
    Tag,
}
impl WatchKind {
    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "community" => Self::Community,
            "question" => Self::Question,
            "topic" => Self::Topic,
            "tag" => Self::Tag,
            _ => return None,
        })
    }
    fn as_str(self) -> &'static str {
        match self {
            Self::Community => "community",
            Self::Question => "question",
            Self::Topic => "topic",
            Self::Tag => "tag",
        }
    }
}

/// Đối tượng phải ĐỌC ĐƯỢC bởi người gọi (không thì NotFound) — chặn dò ID và theo dõi thứ không thấy.
async fn readable_target(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    kind: WatchKind,
    id: Uuid,
) -> Result<(), ServiceError> {
    let ids = eligible(tx, user).await?;
    let community: Option<Uuid> = match kind {
        WatchKind::Community => Some(id),
        WatchKind::Question => sqlx::query_scalar("SELECT community_id FROM questions WHERE id=$1 AND status IN ('open','closed')").bind(id).fetch_optional(&mut **tx).await?,
        WatchKind::Topic => sqlx::query_scalar("SELECT community_id FROM topics WHERE id=$1 AND status IN ('open','closed','archived')").bind(id).fetch_optional(&mut **tx).await?,
        WatchKind::Tag => sqlx::query_scalar("SELECT community_id FROM tags WHERE id=$1").bind(id).fetch_optional(&mut **tx).await?,
    };
    match community {
        Some(c) if ids.contains(&c) => Ok(()),
        _ => Err(ServiceError::NotFound),
    }
}

pub async fn get_watch(
    db: &Db,
    user: Uuid,
    kind: WatchKind,
    id: Uuid,
) -> Result<String, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    readable_target(&mut tx, user, kind, id).await?;
    let l: Option<String> = sqlx::query_scalar(
        "SELECT level FROM watches WHERE user_id=$1 AND target_kind=$2 AND target_id=$3",
    )
    .bind(user)
    .bind(kind.as_str())
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(l.unwrap_or_else(|| "regular".into()))
}

/// `regular` = mặc định ⇒ xóa dòng. Idempotent.
pub async fn set_watch(
    db: &Db,
    user: Uuid,
    kind: WatchKind,
    id: Uuid,
    level: &str,
) -> Result<String, ServiceError> {
    if !matches!(level, "muted" | "regular" | "watching") {
        return Err(ServiceError::Invalid(
            "level phải là muted, regular hoặc watching",
        ));
    }
    let mut tx = db.begin_as(user).await?;
    readable_target(&mut tx, user, kind, id).await?;
    if level == "regular" {
        sqlx::query("DELETE FROM watches WHERE user_id=$1 AND target_kind=$2 AND target_id=$3")
            .bind(user)
            .bind(kind.as_str())
            .bind(id)
            .execute(&mut *tx)
            .await?;
    } else {
        sqlx::query(
            "INSERT INTO watches(user_id,target_kind,target_id,level) VALUES ($1,$2,$3,$4)
             ON CONFLICT (user_id,target_kind,target_id) DO UPDATE SET level = EXCLUDED.level",
        )
        .bind(user)
        .bind(kind.as_str())
        .bind(id)
        .bind(level)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(level.to_string())
}

// -------------------------------------------------------------- mention ----

#[derive(Debug, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct MemberHit {
    pub id: Uuid,
    pub display_name: String,
}

/// Gợi ý mention: tiền tố của từ trong tên, bỏ dấu; tối thiểu 2 ký tự; tối đa 8 kết quả; chỉ thành viên hợp lệ của community.
pub async fn member_suggest(
    db: &Db,
    user: Uuid,
    community_id: Uuid,
    q: &str,
) -> Result<Vec<MemberHit>, ServiceError> {
    let q = q.trim();
    if q.chars().count() < 2 || q.chars().count() > 40 {
        return Err(ServiceError::Invalid("Từ khóa gợi ý dài 2–40 ký tự"));
    }
    let mut tx = db.begin_as(user).await?;
    if !eligible(&mut tx, user).await?.contains(&community_id) {
        return Err(ServiceError::NotFound);
    }
    let esc: String = q
        .chars()
        .flat_map(|c| {
            if matches!(c, '%' | '_' | '\\') {
                vec!['\\', c]
            } else {
                vec![c]
            }
        })
        .collect();
    let rows = sqlx::query_as(
        "SELECT u.id, u.display_name FROM memberships m JOIN users u ON u.id = m.user_id AND u.status = 'active'
         WHERE m.community_id = $1 AND (m.valid_to IS NULL OR m.valid_to > now())
           AND (lower(immutable_unaccent(u.display_name)) LIKE lower(immutable_unaccent($2)) || '%'
             OR lower(immutable_unaccent(u.display_name)) LIKE '% ' || lower(immutable_unaccent($2)) || '%')
         ORDER BY u.display_name LIMIT 8",
    )
    .bind(community_id)
    .bind(esc)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mentions_are_parsed_deduped_and_capped() {
        let a = Uuid::now_v7();
        let b = Uuid::now_v7();
        let md = format!(
            "Chào @[An](user:{a}) và @[Bình](user:{b}), lại @[An](user:{a}) ; hỏng @[X](user:abc) @[Y](user:{a}x)"
        );
        assert_eq!(parse_mentions(&md), vec![a, b]);
        let many: String = (0..9)
            .map(|_| format!("@[N](user:{}) ", Uuid::now_v7()))
            .collect();
        assert_eq!(parse_mentions(&many).len(), MAX_MENTIONS);
        assert!(parse_mentions("không có gì @người").is_empty());
    }
}
