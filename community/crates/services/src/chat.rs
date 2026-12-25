//! Chat (REST): channel → topic → tin nhắn; con trỏ đã đọc; tắt tiếng.
//!
//! Bất biến:
//! * `chat_messages.id` tăng đơn điệu THEO THỨ TỰ COMMIT trong một topic: mọi đường cấp id (gửi, duyệt) khóa hàng topic
//!   trước ⇒ người đọc đã ở con trỏ N không bao giờ bị "chèn" một tin có id < N.
//! * Chưa đọc = số tin `visible` của NGƯỜI KHÁC có id > con trỏ (đếm tối đa `UNREAD_CAP`).
//! * Con trỏ chỉ tiến, không lùi, không vượt tin cuối của topic.
use domain::policy::{Action, Actor, ContentStatus, Target, can, is_staff};
use serde::Serialize;
use sqlx::{Postgres, Transaction};
use store::{Db, outbox};
use uuid::Uuid;

use crate::{
    common::*,
    moderation::{Kind, needs_premod, submit_premod},
    qa::{Created, ServiceError, request_hash},
    search::ELIGIBLE_SQL,
    votes::valid_slug,
};

pub const MESSAGE_MAX: usize = 8000;
pub const TITLE_MAX_CHAT: usize = 120;
pub const UNREAD_CAP: i64 = 100;
pub const PAGE_DEFAULT: i64 = 50;
pub const PAGE_MAX: i64 = 100;
/// Tác giả được sửa tin trong 15 phút (D14).
pub const EDIT_WINDOW_SECS: i64 = 15 * 60;
const MAX_CHANNELS: i64 = 100;
/// Bộ reaction cố định (mã, không phải ký tự), theo đúng thứ tự hiển thị. Phải khớp CHECK ở migration 0009.
pub const REACTIONS: [&str; 6] = ["like", "love", "laugh", "celebrate", "thanks", "eyes"];
/// Số tên tối đa kèm mỗi reaction (tổng số người nằm ở `count`).
const REACTION_NAMES: usize = 10;

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct ChannelView {
    pub id: Uuid,
    pub community_id: Uuid,
    pub slug: String,
    pub name: String,
    pub is_private: bool,
    pub archived: bool,
    pub muted: bool,
    /// Tổng tin chưa đọc của các topic không bị tắt tiếng; tối đa 100 (hiển thị "99+").
    pub unread: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct ChatTopicView {
    pub id: Uuid,
    pub channel_id: Uuid,
    pub community_id: Uuid,
    pub title: String,
    pub resolved: bool,
    pub created_by: Uuid,
    pub last_message_id: i64,
    pub last_message_at: String,
    /// Tác giả tin cuối; None khi tin cuối không còn công khai (ẩn/gỡ/xóa/chờ duyệt).
    pub last_author: Option<String>,
    /// Trích đoạn văn bản thuần của tin cuối (≤ 120 ký tự); None cùng điều kiện với `last_author`.
    pub last_excerpt: Option<String>,
    pub muted: bool,
    pub last_read_message_id: i64,
    /// Tối đa 100.
    pub unread: i64,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ChatTopicPage {
    pub items: Vec<ChatTopicView>,
    /// Truyền vào `before` để lấy trang cũ hơn; None = hết.
    pub next_before: Option<i64>,
}

/// Một dòng trong hộp "Tin nhắn": cuộc trò chuyện và tên kênh chứa nó.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct ChatInboxItem {
    #[serde(flatten)]
    #[sqlx(flatten)]
    pub topic: ChatTopicView,
    pub channel_name: String,
}

/// Một loại reaction trên một tin.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ReactionView {
    /// like | love | laugh | celebrate | thanks | eyes
    pub emoji: String,
    pub count: i64,
    /// Người xem đã thả loại này.
    pub mine: bool,
    /// Tên tối đa 10 người đầu tiên.
    pub names: Vec<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ChatMessageView {
    /// Thứ tự trong topic, dùng làm cursor/con trỏ đã đọc.
    pub id: i64,
    /// Định danh ổn định (sửa, xóa, báo cáo, kiểm duyệt).
    pub uid: Uuid,
    pub topic_id: Uuid,
    pub author_id: Uuid,
    pub author_name: String,
    /// Rỗng nếu người xem không được đọc nội dung (tin đã ẩn/gỡ/xóa).
    pub body_html: String,
    /// Nguồn Markdown, chỉ trả cho tác giả (để sửa).
    pub body_md: Option<String>,
    /// visible | pending | hidden | removed | deleted
    pub status: String,
    pub edited: bool,
    pub created_at: String,
    /// Rỗng với tin không còn công khai.
    pub reactions: Vec<ReactionView>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ChatMessagePage {
    /// Luôn theo thứ tự id tăng dần.
    pub items: Vec<ChatMessageView>,
    /// Còn tin nữa theo hướng đang đọc (`after` ⇒ mới hơn; ngược lại ⇒ cũ hơn).
    pub has_more: bool,
}

#[derive(Debug, Clone, Copy, Serialize, utoipa::ToSchema)]
pub struct ReadState {
    pub last_read_message_id: i64,
    /// Tối đa 100.
    pub unread: i64,
}

fn open_target() -> Target {
    Target {
        status: ContentStatus::Open,
        is_author: false,
    }
}

/// Đếm chưa đọc ($1 = người dùng) trên các topic `t` thỏa `filter`, dừng ở 100. Chưa từng đọc ⇒ chỉ tính tin gửi
/// sau khi vào community (người mới không thấy cả lịch sử là "chưa đọc").
/// CTE MATERIALIZED có chủ đích: (1) loại topic không có gì mới TRƯỚC khi đụng bảng tin nhắn; (2) con trỏ thành cột
/// thường để `m.id > b.cur` dùng được index (dạng COALESCE bị giữ lại làm filter) — xem PHASE4_PROGRESS T1.
fn unread_sql(joins: &str, filter: &str) -> String {
    format!(
        "(WITH b AS MATERIALIZED (
            SELECT t.id, COALESCE(c.last_read_message_id, 0) AS cur, mb.created_at AS joined
            FROM chat_topics t {joins}
            LEFT JOIN chat_read_cursors c ON c.topic_id = t.id AND c.user_id = $1
            LEFT JOIN memberships mb ON mb.community_id = t.community_id AND mb.user_id = $1
            WHERE t.last_message_id > COALESCE(c.last_read_message_id, 0)
              AND (COALESCE(c.last_read_message_id, 0) > 0 OR t.last_message_at >= mb.created_at) AND {filter})
          SELECT count(*) FROM (SELECT 1 FROM b CROSS JOIN LATERAL (SELECT 1 FROM chat_messages m
              WHERE m.topic_id = b.id AND m.id > b.cur AND m.status = 'visible' AND m.author_id <> $1
                AND (b.cur > 0 OR m.created_at >= b.joined) LIMIT {UNREAD_CAP}) s LIMIT {UNREAD_CAP}) z)"
    )
}

struct Ch {
    community_id: Uuid,
    archived: bool,
}

/// Lớp 1 (tường minh, không dựa riêng vào RLS): thành viên hợp lệ, và channel private chỉ cho thành viên channel/staff.
async fn load_channel(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    id: Uuid,
) -> Result<(Ch, Actor), ServiceError> {
    let (community_id, archived, is_private, member): (Uuid, bool, bool, bool) = sqlx::query_as(
        "SELECT community_id, archived, is_private,
                EXISTS (SELECT 1 FROM channel_members m WHERE m.channel_id = channels.id AND m.user_id = $2)
         FROM channels WHERE id = $1",
    )
    .bind(id)
    .bind(user)
    .fetch_optional(&mut **tx)
    .await?
    .ok_or(ServiceError::NotFound)?;
    let actor = actor_for(tx, user, community_id).await?;
    if !can(&actor, Action::Read, &open_target()) || (is_private && !member && !is_staff(&actor)) {
        return Err(ServiceError::NotFound);
    }
    Ok((
        Ch {
            community_id,
            archived,
        },
        actor,
    ))
}

fn topic_view_sql() -> String {
    format!(
        "SELECT o.id, o.channel_id, o.community_id, o.title, o.resolved, o.created_by, o.last_message_id,
            o.last_message_at::text AS last_message_at, lu.display_name AS last_author,
            left(btrim(regexp_replace(regexp_replace(regexp_replace(left(lm.body_md, 1000), '!?\\[([^]]*)\\]\\(attachment:[^)]*\\)?', '[Tệp: \\1]', 'g'), '@\\[([^]]*)\\]\\(user:[0-9a-f-]{{36}}\\)', '@\\1', 'g'), '[*`>#[:space:]]+', ' ', 'g')), 120) AS last_excerpt, COALESCE(oc.muted, false) AS muted,
            COALESCE(oc.last_read_message_id, 0) AS last_read_message_id, {} AS unread
         FROM chat_topics o LEFT JOIN chat_read_cursors oc ON oc.topic_id = o.id AND oc.user_id = $1
         LEFT JOIN chat_messages lm ON lm.id = o.last_message_id AND lm.status = 'visible' LEFT JOIN users lu ON lu.id = lm.author_id",
        unread_sql("", "t.id = o.id")
    )
}

/// Topic chưa có tin nào được công khai (tin mở đầu đang chờ duyệt / bị từ chối) chỉ người tạo và staff thấy.
async fn load_topic(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    id: Uuid,
) -> Result<(ChatTopicView, Ch, Actor), ServiceError> {
    let t: ChatTopicView = sqlx::query_as(&format!("{} WHERE o.id = $2", topic_view_sql()))
        .bind(user)
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(ServiceError::NotFound)?;
    let (ch, actor) = load_channel(tx, user, t.channel_id).await?;
    if t.last_message_id == 0 && t.created_by != user && !is_staff(&actor) {
        return Err(ServiceError::NotFound);
    }
    Ok((t, ch, actor))
}

// ---------------------------------------------------------------- channel ----

pub async fn list_channels(
    db: &Db,
    user: Uuid,
    community_id: Uuid,
) -> Result<Vec<ChannelView>, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let actor = actor_for(&mut tx, user, community_id).await?;
    if !can(&actor, Action::Read, &open_target()) {
        return Err(ServiceError::NotFound);
    }
    let rows = sqlx::query_as(&format!(
        "SELECT ch.id, ch.community_id, ch.slug, ch.name, ch.is_private, ch.archived, COALESCE(p.muted, false) AS muted,
                {} AS unread
         FROM channels ch LEFT JOIN chat_channel_prefs p ON p.channel_id = ch.id AND p.user_id = $1
         WHERE ch.community_id = $2
           AND (NOT ch.is_private OR $3 OR EXISTS (SELECT 1 FROM channel_members m WHERE m.channel_id = ch.id AND m.user_id = $1))
         ORDER BY ch.archived, (ch.slug <> 'chung'), ch.name, ch.id",
        unread_sql("", "t.channel_id = ch.id AND NOT COALESCE(c.muted, false)")
    ))
    .bind(user)
    .bind(community_id)
    .bind(is_staff(&actor))
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(rows)
}

async fn channel_view(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    id: Uuid,
) -> Result<ChannelView, ServiceError> {
    Ok(sqlx::query_as(
        "SELECT ch.id, ch.community_id, ch.slug, ch.name, ch.is_private, ch.archived, COALESCE(p.muted, false) AS muted, 0::bigint AS unread
         FROM channels ch LEFT JOIN chat_channel_prefs p ON p.channel_id = ch.id AND p.user_id = $1 WHERE ch.id = $2",
    )
    .bind(user)
    .bind(id)
    .fetch_one(&mut **tx)
    .await?)
}

fn check_channel_name(name: &str) -> Result<&str, ServiceError> {
    let n = name.trim();
    if !(1..=60).contains(&n.chars().count()) {
        return Err(ServiceError::Invalid("Tên kênh dài 1–60 ký tự"));
    }
    Ok(n)
}

pub async fn create_channel(
    db: &Db,
    user: Uuid,
    community_id: Uuid,
    slug: &str,
    name: &str,
) -> Result<ChannelView, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    require_admin(&mut tx, user, community_id).await?;
    let (slug, name) = (slug.trim(), check_channel_name(name)?);
    if !valid_slug(slug) {
        return Err(ServiceError::Invalid("Slug a-z/0-9/gạch ngang, 1–35 ký tự"));
    }
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('channel:' || $1::text, 0))")
        .bind(community_id)
        .execute(&mut *tx)
        .await?;
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM channels WHERE community_id = $1")
        .bind(community_id)
        .fetch_one(&mut *tx)
        .await?;
    if n >= MAX_CHANNELS {
        return Err(ServiceError::Conflict("Cộng đồng đã đạt số kênh tối đa"));
    }
    let id = Uuid::now_v7();
    let done = sqlx::query(
        "INSERT INTO channels(id, community_id, slug, name) VALUES ($1,$2,$3,$4) ON CONFLICT DO NOTHING",
    )
    .bind(id)
    .bind(community_id)
    .bind(slug)
    .bind(name)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if done == 0 {
        return Err(ServiceError::Conflict("Kênh đã tồn tại"));
    }
    let v = channel_view(&mut tx, user, id).await?;
    tx.commit().await?;
    Ok(v)
}

async fn require_admin(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    community_id: Uuid,
) -> Result<(), ServiceError> {
    let actor = actor_for(tx, user, community_id).await?;
    if !can(&actor, Action::Read, &open_target()) {
        return Err(ServiceError::NotFound);
    }
    // Administer không xét access/silence ⇒ đòi thêm Create (quyền ghi đầy đủ).
    if !can(&actor, Action::Administer, &open_target())
        || !can(&actor, Action::Create, &open_target())
    {
        return Err(ServiceError::Forbidden);
    }
    Ok(())
}

/// Đổi tên / lưu trữ kênh. Lưu trữ và mở lại được ghi modlog (kèm lý do).
pub async fn update_channel(
    db: &Db,
    user: Uuid,
    id: Uuid,
    name: Option<&str>,
    archived: Option<bool>,
    reason: Option<&str>,
) -> Result<ChannelView, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let (ch, _) = load_channel(&mut tx, user, id).await?;
    require_admin(&mut tx, user, ch.community_id).await?;
    if let Some(n) = name {
        sqlx::query("UPDATE channels SET name = $2 WHERE id = $1")
            .bind(id)
            .bind(check_channel_name(n)?)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(a) = archived {
        let reason = require_reason(reason)?;
        let n = sqlx::query("UPDATE channels SET archived = $2 WHERE id = $1 AND archived <> $2")
            .bind(id)
            .bind(a)
            .execute(&mut *tx)
            .await?
            .rows_affected();
        if n == 1 {
            let kind = if a { "close" } else { "reopen" };
            modlog(&mut tx, ch.community_id, user, kind, "channel", id, reason).await?;
        }
    }
    let v = channel_view(&mut tx, user, id).await?;
    tx.commit().await?;
    Ok(v)
}

pub async fn mute_channel(
    db: &Db,
    user: Uuid,
    id: Uuid,
    muted: bool,
) -> Result<bool, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    load_channel(&mut tx, user, id).await?;
    sqlx::query(
        "INSERT INTO chat_channel_prefs(user_id, channel_id, muted) VALUES ($1,$2,$3)
         ON CONFLICT (user_id, channel_id) DO UPDATE SET muted = EXCLUDED.muted",
    )
    .bind(user)
    .bind(id)
    .bind(muted)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(muted)
}

// ------------------------------------------------------------------ topic ----

pub async fn list_topics(
    db: &Db,
    user: Uuid,
    channel_id: Uuid,
    before: Option<i64>,
    limit: Option<i64>,
) -> Result<ChatTopicPage, ServiceError> {
    let limit = limit.unwrap_or(PAGE_DEFAULT).clamp(1, PAGE_MAX);
    let mut tx = db.begin_as(user).await?;
    load_channel(&mut tx, user, channel_id).await?;
    // id tin nhắn là duy nhất toàn bảng ⇒ last_message_id đủ làm cursor, không cần cột phụ.
    let mut items: Vec<ChatTopicView> = sqlx::query_as(&format!(
        "{} WHERE o.channel_id = $2 AND o.last_message_id > 0
           AND ($3::bigint IS NULL OR o.last_message_id < $3) ORDER BY o.last_message_id DESC LIMIT $4",
        topic_view_sql()
    ))
    .bind(user)
    .bind(channel_id)
    .bind(before)
    .bind(limit + 1)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    let more = items.len() as i64 > limit;
    items.truncate(limit as usize);
    let next_before = more
        .then(|| items.last().map(|t| t.last_message_id))
        .flatten();
    Ok(ChatTopicPage { items, next_before })
}

pub async fn get_topic(db: &Db, user: Uuid, id: Uuid) -> Result<ChatTopicView, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let (t, _, _) = load_topic(&mut tx, user, id).await?;
    tx.rollback().await?;
    Ok(t)
}

fn check_chat_title(t: &str) -> Result<&str, ServiceError> {
    let t = t.trim();
    if !(1..=TITLE_MAX_CHAT).contains(&t.chars().count()) {
        return Err(ServiceError::Invalid("Tên chủ đề dài 1–120 ký tự"));
    }
    Ok(t)
}

fn check_message(b: &str) -> Result<(), ServiceError> {
    if b.trim().is_empty() || b.chars().count() > MESSAGE_MAX {
        return Err(ServiceError::Invalid("Tin nhắn dài 1–8000 ký tự"));
    }
    Ok(())
}

fn require_post(ch: &Ch, actor: &Actor) -> Result<(), ServiceError> {
    if !can(actor, Action::Create, &open_target()) {
        return Err(ServiceError::Forbidden);
    }
    if ch.archived {
        return Err(ServiceError::Conflict("Kênh đã được lưu trữ"));
    }
    Ok(())
}

/// Tạo topic cùng tin nhắn đầu tiên (không có topic rỗng). Trả về tin nhắn đầu tiên (chứa `topic_id`).
pub async fn create_topic(
    db: &Db,
    user: Uuid,
    channel_id: Uuid,
    title: &str,
    body_md: &str,
    idem: Option<&str>,
) -> Result<Created, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let (ch, actor) = load_channel(&mut tx, user, channel_id).await?;
    require_post(&ch, &actor)?;
    let title = check_chat_title(title)?;
    check_message(body_md)?;
    if let Some(key) = idem {
        let hash = request_hash(&["chat_topic", &channel_id.to_string(), title, body_md]);
        if let Begin::Replay(view) = idem_begin(&mut tx, user, key, &hash).await? {
            return Ok(Created {
                view,
                replayed: true,
            });
        }
    }
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO chat_topics(id, channel_id, community_id, title, created_by) VALUES ($1,$2,$3,$4,$5)")
        .bind(id)
        .bind(channel_id)
        .bind(ch.community_id)
        .bind(title)
        .bind(user)
        .execute(&mut *tx)
        .await?;
    insert_message(
        tx,
        user,
        &actor,
        id,
        channel_id,
        ch.community_id,
        body_md,
        idem,
    )
    .await
}

/// Đổi tên / đánh dấu đã giải quyết: người tạo topic hoặc staff.
pub async fn update_topic(
    db: &Db,
    user: Uuid,
    id: Uuid,
    title: Option<&str>,
    resolved: Option<bool>,
) -> Result<ChatTopicView, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let (t, ch, actor) = load_topic(&mut tx, user, id).await?;
    require_post(&ch, &actor)?;
    if t.created_by != user && !can(&actor, Action::Moderate, &open_target()) {
        return Err(ServiceError::Forbidden);
    }
    let title = title.map(check_chat_title).transpose()?;
    sqlx::query("UPDATE chat_topics SET title = COALESCE($2, title), resolved = COALESCE($3, resolved) WHERE id = $1")
        .bind(id)
        .bind(title)
        .bind(resolved)
        .execute(&mut *tx)
        .await?;
    outbox::enqueue(
        &mut tx,
        "chat.topic.changed",
        &serde_json::json!({ "topic_id": id, "channel_id": t.channel_id, "community_id": t.community_id }),
    )
    .await?;
    let (t, _, _) = load_topic(&mut tx, user, id).await?;
    tx.commit().await?;
    Ok(t)
}

pub async fn mute_topic(db: &Db, user: Uuid, id: Uuid, muted: bool) -> Result<bool, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    load_topic(&mut tx, user, id).await?;
    sqlx::query(
        "INSERT INTO chat_read_cursors(user_id, topic_id, muted) VALUES ($1,$2,$3)
         ON CONFLICT (user_id, topic_id) DO UPDATE SET muted = EXCLUDED.muted, updated_at = now()",
    )
    .bind(user)
    .bind(id)
    .bind(muted)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(muted)
}

/// Đặt con trỏ đã đọc: chỉ tiến, kẹp ở tin cuối của topic. Idempotent, an toàn khi nhiều tab gửi lệch thứ tự.
pub async fn mark_read(
    db: &Db,
    user: Uuid,
    id: Uuid,
    last_read: i64,
) -> Result<ReadState, ServiceError> {
    if last_read < 0 {
        return Err(ServiceError::Invalid("last_read_message_id không hợp lệ"));
    }
    let mut tx = db.begin_as(user).await?;
    let (t, _, _) = load_topic(&mut tx, user, id).await?;
    sqlx::query(
        "INSERT INTO chat_read_cursors(user_id, topic_id, last_read_message_id) VALUES ($1,$2,$3)
         ON CONFLICT (user_id, topic_id) DO UPDATE
         SET last_read_message_id = GREATEST(chat_read_cursors.last_read_message_id, EXCLUDED.last_read_message_id), updated_at = now()",
    )
    .bind(user)
    .bind(id)
    .bind(last_read.min(t.last_message_id))
    .execute(&mut *tx)
    .await?;
    let (t, _, _) = load_topic(&mut tx, user, id).await?;
    // Đã đọc tới tin nhắc tên mình ⇒ chuông không cần báo tin đó nữa.
    sqlx::query(
        "UPDATE notifications SET read_at = now() WHERE user_id = $1 AND object_kind = 'chat_topic' AND object_id = $2
           AND read_at IS NULL AND chat_message_id <= $3",
    )
    .bind(user)
    .bind(id)
    .bind(t.last_read_message_id)
    .execute(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(ReadState {
        last_read_message_id: t.last_read_message_id,
        unread: t.unread,
    })
}

/// Badge tổng: mọi community còn quyền; bỏ topic/channel bị tắt tiếng và channel đã lưu trữ. Tối đa 100.
pub async fn unread_total(db: &Db, user: Uuid) -> Result<i64, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let ids: Vec<Uuid> = sqlx::query_scalar(ELIGIBLE_SQL)
        .bind(user)
        .fetch_all(&mut *tx)
        .await?;
    let sql = unread_sql(
        "JOIN channels ch ON ch.id = t.channel_id AND NOT ch.archived
         LEFT JOIN chat_channel_prefs p ON p.channel_id = ch.id AND p.user_id = $1",
        "t.community_id = ANY($2) AND NOT COALESCE(p.muted, false) AND NOT COALESCE(c.muted, false)",
    );
    let n: i64 = sqlx::query_scalar(&format!("SELECT {sql}"))
        .bind(user)
        .bind(&ids)
        .fetch_one(&mut *tx)
        .await?;
    tx.rollback().await?;
    Ok(n)
}

const INBOX_MAX: usize = 50;

/// Hộp "Tin nhắn": mọi cuộc trò chuyện còn tin chưa đọc (mới nhất trước), rồi vài cuộc gần đây đã đọc.
/// Phạm vi giống `unread_total`: bỏ kênh và chủ đề đã tắt tiếng, kênh đã lưu trữ.
pub async fn inbox(db: &Db, user: Uuid) -> Result<Vec<ChatInboxItem>, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let communities: Vec<Uuid> = sqlx::query_scalar(ELIGIBLE_SQL)
        .bind(user)
        .fetch_all(&mut *tx)
        .await?;
    // Chọn topic trước bằng con trỏ đã đọc, chỉ đếm và lấy trích đoạn cho các topic được chọn.
    let ids: Vec<Uuid> = sqlx::query_scalar(
        "WITH mine AS MATERIALIZED (
            SELECT t.id, t.last_message_id, t.last_message_id > COALESCE(c.last_read_message_id, 0)
                AND (COALESCE(c.last_read_message_id, 0) > 0 OR t.last_message_at >= mb.created_at) AS fresh
            FROM chat_topics t
            JOIN channels ch ON ch.id = t.channel_id AND NOT ch.archived
            JOIN memberships mb ON mb.community_id = t.community_id AND mb.user_id = $1
            LEFT JOIN chat_channel_prefs p ON p.channel_id = ch.id AND p.user_id = $1
            LEFT JOIN chat_read_cursors c ON c.topic_id = t.id AND c.user_id = $1
            WHERE t.community_id = ANY($2) AND t.last_message_id > 0
              AND NOT COALESCE(p.muted, false) AND NOT COALESCE(c.muted, false)
              AND (NOT ch.is_private OR mb.role IN ('moderator', 'admin')
                   OR EXISTS (SELECT 1 FROM channel_members m WHERE m.channel_id = ch.id AND m.user_id = $1)))
         (SELECT id FROM mine WHERE fresh ORDER BY last_message_id DESC LIMIT 100)
         UNION (SELECT id FROM mine ORDER BY last_message_id DESC LIMIT 10)",
    )
    .bind(user)
    .bind(&communities)
    .fetch_all(&mut *tx)
    .await?;
    let mut items: Vec<ChatInboxItem> = sqlx::query_as(&format!(
        "SELECT v.*, ch.name AS channel_name FROM ({} WHERE o.id = ANY($2)) v JOIN channels ch ON ch.id = v.channel_id
         ORDER BY v.unread = 0, v.last_message_id DESC",
        topic_view_sql()
    ))
    .bind(user)
    .bind(&ids)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    items.truncate(INBOX_MAX);
    Ok(items)
}

// --------------------------------------------------------------- tin nhắn ----

#[derive(Clone, sqlx::FromRow)]
pub(crate) struct MsgRow {
    id: i64,
    pub(crate) uid: Uuid,
    topic_id: Uuid,
    pub(crate) author_id: Uuid,
    author_name: String,
    body_md: String,
    body_html: String,
    pub(crate) status: String,
    edited: bool,
    created_at: String,
    #[sqlx(skip)]
    reactions: Vec<Reacted>,
}

#[derive(Clone)]
struct Reacted {
    emoji: String,
    users: Vec<Uuid>,
    names: Vec<String>,
}

impl MsgRow {
    /// Bit i bật ⇔ `user` đã thả REACTIONS[i]. Hai người cùng mặt nạ thấy cùng một khung (xem `Loaded::class`).
    pub(crate) fn reaction_mask(&self, user: Uuid) -> u8 {
        self.reactions
            .iter()
            .filter(|r| r.users.contains(&user))
            .filter_map(|r| REACTIONS.iter().position(|e| *e == r.emoji))
            .fold(0, |m, i| m | 1 << i)
    }
}

/// Nạp reaction cho cả lô tin bằng một truy vấn. Tin không còn công khai không kèm reaction.
pub(crate) async fn load_reactions(
    tx: &mut Transaction<'_, Postgres>,
    rows: &mut [MsgRow],
) -> Result<(), ServiceError> {
    let ids: Vec<i64> = rows
        .iter()
        .filter(|r| r.status == "visible")
        .map(|r| r.id)
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    let found: Vec<(i64, String, Vec<Uuid>, Vec<String>)> = sqlx::query_as(
        "SELECT r.message_id, r.emoji, array_agg(r.user_id ORDER BY r.created_at, r.user_id),
                (array_agg(u.display_name ORDER BY r.created_at, r.user_id))[1:$3]
         FROM chat_reactions r JOIN users u ON u.id = r.user_id WHERE r.message_id = ANY($1)
         GROUP BY r.message_id, r.emoji ORDER BY r.message_id, array_position($2::text[], r.emoji)",
    )
    .bind(&ids)
    .bind(REACTIONS.as_slice())
    .bind(REACTION_NAMES as i32)
    .fetch_all(&mut **tx)
    .await?;
    let mut by: std::collections::HashMap<i64, Vec<Reacted>> = Default::default();
    for (id, emoji, users, names) in found {
        by.entry(id).or_default().push(Reacted {
            emoji,
            users,
            names,
        });
    }
    for r in rows {
        r.reactions = by.remove(&r.id).unwrap_or_default();
    }
    Ok(())
}

pub(crate) const M_SQL: &str = "SELECT m.id, m.uid, m.topic_id, m.author_id, u.display_name AS author_name, m.body_md, m.body_html, m.status,
    (m.edited_at IS NOT NULL) AS edited, m.created_at::text AS created_at FROM chat_messages m JOIN users u ON u.id = m.author_id";

/// Áp quyền đọc nội dung: tin đã ẩn/gỡ/xóa trở thành "bia mộ" (không kèm nội dung) với người không được xem.
pub(crate) fn view(r: MsgRow, user: Uuid, actor: &Actor) -> ChatMessageView {
    let mine = r.author_id == user;
    let readable = can(
        actor,
        Action::Read,
        &Target {
            status: status_of(&r.status),
            is_author: mine,
        },
    );
    ChatMessageView {
        id: r.id,
        uid: r.uid,
        topic_id: r.topic_id,
        author_id: r.author_id,
        author_name: r.author_name,
        body_html: if readable { r.body_html } else { String::new() },
        body_md: (readable && mine).then_some(r.body_md),
        status: r.status,
        edited: r.edited,
        created_at: r.created_at,
        reactions: r
            .reactions
            .into_iter()
            .map(|x| ReactionView {
                emoji: x.emoji,
                count: x.users.len() as i64,
                mine: x.users.contains(&user),
                names: x.names,
            })
            .collect(),
    }
}

pub async fn list_messages(
    db: &Db,
    user: Uuid,
    topic_id: Uuid,
    before: Option<i64>,
    after: Option<i64>,
    limit: Option<i64>,
) -> Result<ChatMessagePage, ServiceError> {
    if before.is_some() && after.is_some() {
        return Err(ServiceError::Invalid(
            "Chỉ dùng một trong hai: before hoặc after",
        ));
    }
    let limit = limit.unwrap_or(PAGE_DEFAULT).clamp(1, PAGE_MAX);
    let mut tx = db.begin_as(user).await?;
    let (_, _, actor) = load_topic(&mut tx, user, topic_id).await?;
    let (cmp, order, at) = match after {
        Some(a) => (">", "ASC", Some(a)),
        None => ("<", "DESC", before),
    };
    // Tin chờ duyệt chỉ tác giả và staff thấy (không để lộ bia mộ: khi duyệt tin sẽ nhận id mới).
    let mut rows: Vec<MsgRow> = sqlx::query_as(&format!(
        "{M_SQL} WHERE m.topic_id = $1 AND ($2::bigint IS NULL OR m.id {cmp} $2) AND (m.status <> 'pending' OR m.author_id = $3 OR $4)
         ORDER BY m.id {order} LIMIT $5"
    ))
    .bind(topic_id)
    .bind(at)
    .bind(user)
    .bind(is_staff(&actor))
    .bind(limit + 1)
    .fetch_all(&mut *tx)
    .await?;
    let has_more = rows.len() as i64 > limit;
    rows.truncate(limit as usize);
    load_reactions(&mut tx, &mut rows).await?;
    tx.rollback().await?;
    if after.is_none() {
        rows.reverse();
    }
    Ok(ChatMessagePage {
        items: rows.into_iter().map(|r| view(r, user, &actor)).collect(),
        has_more,
    })
}

pub async fn send_message(
    db: &Db,
    user: Uuid,
    topic_id: Uuid,
    body_md: &str,
    idem: Option<&str>,
) -> Result<Created, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let (t, ch, actor) = load_topic(&mut tx, user, topic_id).await?;
    require_post(&ch, &actor)?;
    check_message(body_md)?;
    if let Some(key) = idem {
        let hash = request_hash(&["chat_message", &topic_id.to_string(), body_md]);
        if let Begin::Replay(view) = idem_begin(&mut tx, user, key, &hash).await? {
            return Ok(Created {
                view,
                replayed: true,
            });
        }
    }
    insert_message(
        tx,
        user,
        &actor,
        topic_id,
        t.channel_id,
        t.community_id,
        body_md,
        idem,
    )
    .await
}

/// Chèn tin và commit. Khóa hàng topic TRƯỚC khi cấp id ⇒ thứ tự id = thứ tự commit trong topic.
#[allow(clippy::too_many_arguments)]
async fn insert_message(
    mut tx: Transaction<'_, Postgres>,
    user: Uuid,
    actor: &Actor,
    topic_id: Uuid,
    channel_id: Uuid,
    community_id: Uuid,
    body_md: &str,
    idem: Option<&str>,
) -> Result<Created, ServiceError> {
    let pending = needs_premod(&mut tx, actor, community_id, user, None).await?;
    let uid = Uuid::now_v7();
    let html =
        crate::attachments::render(&mut tx, user, community_id, "chat_message", uid, body_md)
            .await?;
    lock_topic(&mut tx, topic_id).await?;
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO chat_messages(uid, topic_id, channel_id, community_id, author_id, body_md, body_html, status)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id",
    )
    .bind(uid)
    .bind(topic_id)
    .bind(channel_id)
    .bind(community_id)
    .bind(user)
    .bind(body_md)
    .bind(html)
    .bind(if pending { "pending" } else { "visible" })
    .fetch_one(&mut *tx)
    .await?;
    if pending {
        submit_premod(&mut tx, community_id, Kind::ChatMessage, uid).await?;
    } else {
        announce(&mut tx, id, uid, topic_id, channel_id, community_id, user).await?;
    }
    let row: MsgRow = sqlx::query_as(&format!("{M_SQL} WHERE m.uid = $1"))
        .bind(uid)
        .fetch_one(&mut *tx)
        .await?;
    let out = serde_json::to_value(view(row, user, actor))
        .map_err(|_| ServiceError::Invalid("serialize"))?;
    if let Some(key) = idem {
        idem_finish(&mut tx, user, key, &out).await?;
    }
    tx.commit().await?;
    Ok(Created {
        view: out,
        replayed: false,
    })
}

async fn lock_topic(tx: &mut Transaction<'_, Postgres>, id: Uuid) -> Result<(), ServiceError> {
    sqlx::query("SELECT 1 FROM chat_topics WHERE id = $1 FOR UPDATE")
        .bind(id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

/// Tin vừa trở nên công khai: đẩy topic lên và phát sự kiện (cùng transaction).
async fn announce(
    tx: &mut Transaction<'_, Postgres>,
    id: i64,
    uid: Uuid,
    topic_id: Uuid,
    channel_id: Uuid,
    community_id: Uuid,
    author: Uuid,
) -> Result<(), ServiceError> {
    sqlx::query("UPDATE chat_topics SET last_message_id = GREATEST(last_message_id, $2), last_message_at = now() WHERE id = $1")
        .bind(topic_id)
        .bind(id)
        .execute(&mut **tx)
        .await?;
    outbox::enqueue(
        tx,
        "chat.message.created",
        &serde_json::json!({ "message_id": id, "uid": uid, "topic_id": topic_id, "channel_id": channel_id, "community_id": community_id, "author_id": author }),
    )
    .await?;
    Ok(())
}

/// Duyệt tin chờ: cấp id MỚI (nếu giữ id cũ, người đã đọc qua vị trí đó sẽ không bao giờ thấy tin là chưa đọc).
pub(crate) async fn publish_approved(
    tx: &mut Transaction<'_, Postgres>,
    uid: Uuid,
) -> Result<(), ServiceError> {
    let (topic, channel, community, author): (Uuid, Uuid, Uuid, Uuid) = sqlx::query_as(
        "SELECT topic_id, channel_id, community_id, author_id FROM chat_messages WHERE uid = $1",
    )
    .bind(uid)
    .fetch_one(&mut **tx)
    .await?;
    lock_topic(tx, topic).await?;
    let id: i64 = sqlx::query_scalar(
        "UPDATE chat_messages SET id = DEFAULT, created_at = now() WHERE uid = $1 RETURNING id",
    )
    .bind(uid)
    .fetch_one(&mut **tx)
    .await?;
    announce(tx, id, uid, topic, channel, community, author).await
}

/// Nội dung/trạng thái một tin công khai thay đổi (sửa, xóa, ẩn, gỡ, khôi phục) ⇒ sự kiện cho lớp realtime (T2).
pub(crate) async fn message_changed(
    tx: &mut Transaction<'_, Postgres>,
    uid: Uuid,
) -> Result<(), ServiceError> {
    sqlx::query(
        "INSERT INTO outbox(event_type, payload) SELECT 'chat.message.changed', jsonb_build_object('message_id', id, 'uid', uid,
           'topic_id', topic_id, 'channel_id', channel_id, 'community_id', community_id, 'author_id', author_id) FROM chat_messages WHERE uid = $1",
    )
    .bind(uid)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

async fn load_message(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    uid: Uuid,
) -> Result<(MsgRow, Ch, Actor, Target), ServiceError> {
    let r: MsgRow = sqlx::query_as(&format!("{M_SQL} WHERE m.uid = $1"))
        .bind(uid)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(ServiceError::NotFound)?;
    let (_, ch, actor) = load_topic(tx, user, r.topic_id).await?;
    let target = Target {
        status: status_of(&r.status),
        is_author: r.author_id == user,
    };
    if !can(&actor, Action::Read, &target) {
        return Err(ServiceError::NotFound);
    }
    let mut r = [r];
    load_reactions(tx, &mut r).await?;
    let [r] = r;
    Ok((r, ch, actor, target))
}

/// Lỗi `NotFound` nếu người dùng không xem được nội dung này (dùng khi tải tệp đính kèm).
pub(crate) async fn check_readable(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    id: Uuid,
) -> Result<(), ServiceError> {
    load_message(tx, user_id, id).await?;
    Ok(())
}

/// Chỉ tác giả, trong 15 phút (tính bằng đồng hồ DB). Staff không sửa lời người khác — chỉ ẩn/gỡ qua moderation.
pub async fn edit_message(
    db: &Db,
    user: Uuid,
    uid: Uuid,
    body_md: &str,
) -> Result<ChatMessageView, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let (r, ch, actor, target) = load_message(&mut tx, user, uid).await?;
    if !can(&actor, Action::EditOwn, &target) {
        return Err(ServiceError::Forbidden);
    }
    require_post(&ch, &actor)?;
    check_message(body_md)?;
    if r.body_md == body_md {
        return Ok(view(r, user, &actor));
    }
    let html =
        crate::attachments::rerender(&mut tx, user, ch.community_id, "chat_message", uid, body_md)
            .await?;
    let n = sqlx::query(
        "UPDATE chat_messages SET body_md = $2, body_html = $3, edited_at = now()
         WHERE uid = $1 AND status = $4 AND created_at > now() - make_interval(secs => $5)",
    )
    .bind(uid)
    .bind(body_md)
    .bind(html)
    .bind(&r.status)
    .bind(EDIT_WINDOW_SECS as f64)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n != 1 {
        return Err(ServiceError::Conflict(
            "Đã quá 15 phút hoặc tin vừa thay đổi, không sửa được nữa",
        ));
    }
    if r.status == "visible" {
        message_changed(&mut tx, uid).await?;
    }
    let (r, _, actor, _) = load_message(&mut tx, user, uid).await?;
    tx.commit().await?;
    Ok(view(r, user, &actor))
}

/// Tác giả xóa mềm tin của mình. Staff gỡ tin người khác qua `moderation::moderate` (bắt buộc lý do, có modlog).
pub async fn delete_message(db: &Db, user: Uuid, uid: Uuid) -> Result<(), ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let (r, _, actor, target) = load_message(&mut tx, user, uid).await?;
    if !can(&actor, Action::EditOwn, &target) {
        return Err(ServiceError::Forbidden);
    }
    let n = sqlx::query(
        "UPDATE chat_messages SET status = 'deleted' WHERE uid = $1 AND status = 'visible'",
    )
    .bind(uid)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n != 1 {
        return Err(ServiceError::Conflict(if r.status == "pending" {
            "Tin đang chờ duyệt, chưa xóa được"
        } else {
            "Tin vừa thay đổi, vui lòng tải lại"
        }));
    }
    message_changed(&mut tx, uid).await?;
    tx.commit().await?;
    Ok(())
}

/// Thả/bỏ một reaction trên tin công khai. Idempotent theo (người, tin, loại); chỉ phát sự kiện khi có thay đổi thật.
pub async fn react(
    db: &Db,
    user: Uuid,
    uid: Uuid,
    emoji: &str,
    on: bool,
) -> Result<(), ServiceError> {
    if !REACTIONS.contains(&emoji) {
        return Err(ServiceError::Invalid("Reaction không được hỗ trợ"));
    }
    let mut tx = db.begin_as(user).await?;
    let (r, ch, actor, _) = load_message(&mut tx, user, uid).await?;
    require_post(&ch, &actor)?;
    // Khóa chia sẻ: tin không thể bị gỡ/xóa giữa lúc kiểm trạng thái và lúc ghi.
    let id: Option<i64> = sqlx::query_scalar(
        "SELECT id FROM chat_messages WHERE uid = $1 AND status = 'visible' FOR SHARE",
    )
    .bind(r.uid)
    .fetch_optional(&mut *tx)
    .await?;
    let id = id.ok_or(ServiceError::Conflict("Tin này không còn nhận reaction"))?;
    let sql = if on {
        "INSERT INTO chat_reactions(message_id, user_id, emoji) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING"
    } else {
        "DELETE FROM chat_reactions WHERE message_id = $1 AND user_id = $2 AND emoji = $3"
    };
    let n = sqlx::query(sql)
        .bind(id)
        .bind(user)
        .bind(emoji)
        .execute(&mut *tx)
        .await?
        .rows_affected();
    if n > 0 {
        message_changed(&mut tx, uid).await?;
    }
    tx.commit().await?;
    Ok(())
}
