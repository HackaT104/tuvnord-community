//! Diễn đàn: category → topic → post (phẳng, có reply_to), like, bookmark, thao tác của staff trên topic.
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use domain::policy::{Action, Actor, ContentStatus, Target, can, can_post_in_category, can_vote};
use serde::Serialize;
use sqlx::{Postgres, Transaction};
use store::{Db, outbox};
use uuid::Uuid;

use crate::{
    common::*,
    qa::{Created, RevisionView, ServiceError, request_hash},
    votes::valid_slug,
};

pub const TOPIC_TITLE_MIN: usize = 6;
pub const TOPIC_TITLE_MAX: usize = 200;
pub const PAGE_DEFAULT: i64 = 20;
pub const PAGE_MAX: i64 = 50;

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct CategoryView {
    pub id: Uuid,
    pub parent_id: Option<Uuid>,
    pub slug: String,
    pub name: String,
    pub position: i32,
    /// everyone | experts | staff — ai được mở topic mới.
    pub posting: String,
    /// Người đang xem có mở được topic mới ở đây không.
    #[sqlx(default)]
    pub can_post: bool,
}

/// Một cộng đồng mà người xem là quản trị viên, kèm mọi chuyên mục.
#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct ManagedCommunity {
    pub id: Uuid,
    pub kind: String,
    pub name: String,
    pub categories: Vec<CategoryView>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct TopicSummary {
    pub id: Uuid,
    pub category_id: Uuid,
    pub author_id: Uuid,
    pub author_name: String,
    pub title: String,
    pub status: String,
    pub pinned: bool,
    pub post_count: i32,
    pub last_post_at: String,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct TopicPage {
    pub items: Vec<TopicSummary>,
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct TopicView {
    pub id: Uuid,
    pub community_id: Uuid,
    pub category_id: Uuid,
    pub author_id: Uuid,
    pub author_name: String,
    pub title: String,
    pub status: String,
    pub pinned: bool,
    pub post_count: i32,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema, sqlx::FromRow)]
pub struct PostView {
    pub id: Uuid,
    pub topic_id: Uuid,
    pub post_number: i32,
    pub reply_to_post_number: Option<i32>,
    pub author_id: Uuid,
    pub author_name: String,
    /// HTML đã sanitize ở server.
    pub body_html: String,
    pub status: String,
    pub like_count: i32,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct PostPage {
    pub items: Vec<PostView>,
    /// Truyền làm `after` để lấy trang kế; `null` nếu hết.
    pub next_after: Option<i32>,
}

const T_VIEW_SQL: &str = "SELECT t.id, t.community_id, t.category_id, t.author_id, u.display_name AS author_name, t.title, t.status, t.pinned, t.post_count,
    t.created_at::text AS created_at FROM topics t JOIN users u ON u.id = t.author_id";
const P_VIEW_SQL: &str = "SELECT p.id, p.topic_id, p.post_number, p.reply_to_post_number, p.author_id, u.display_name AS author_name, p.body_html, p.status, p.like_count,
    p.created_at::text AS created_at, p.updated_at::text AS updated_at FROM posts p JOIN users u ON u.id = p.author_id";

fn ser<T: Serialize>(v: T) -> Result<serde_json::Value, ServiceError> {
    serde_json::to_value(v).map_err(|_| ServiceError::Invalid("serialize"))
}

fn open_target() -> Target {
    Target {
        status: ContentStatus::Open,
        is_author: false,
    }
}

// ---------- Category ----------

pub async fn list_categories(
    db: &Db,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<Vec<CategoryView>, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    if !can(&actor, Action::Read, &open_target()) {
        return Err(ServiceError::NotFound);
    }
    let rows = categories_of(&mut tx, &actor, community_id).await?;
    tx.rollback().await?;
    Ok(rows)
}

async fn categories_of(
    tx: &mut Transaction<'_, Postgres>,
    actor: &Actor,
    community_id: Uuid,
) -> Result<Vec<CategoryView>, ServiceError> {
    let mut rows: Vec<CategoryView> = sqlx::query_as("SELECT id, parent_id, slug, name, position, posting FROM categories WHERE community_id = $1 ORDER BY position, slug").bind(community_id).fetch_all(&mut **tx).await?;
    for c in &mut rows {
        c.can_post = can_post(actor, &c.posting);
    }
    Ok(rows)
}

fn can_post(actor: &Actor, posting: &str) -> bool {
    can(actor, Action::Create, &open_target()) && can_post_in_category(actor, posting)
}

/// Mọi cộng đồng người này quản trị. Rỗng nếu không quản trị nơi nào.
pub async fn list_managed(db: &Db, user_id: Uuid) -> Result<Vec<ManagedCommunity>, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let near: Vec<(Uuid, String, String)> = sqlx::query_as(concat!(
        "SELECT c.id, c.kind, c.name ",
        crate::community::my_communities_from!(),
        " AND m.role = 'admin' ORDER BY (c.kind <> 'global'), c.name, c.id"
    ))
    .bind(user_id)
    .fetch_all(&mut *tx)
    .await?;
    let mut out = vec![];
    for (id, kind, name) in near {
        let actor = actor_for(&mut tx, user_id, id).await?;
        if can(&actor, Action::Administer, &open_target()) {
            let categories = categories_of(&mut tx, &actor, id).await?;
            out.push(ManagedCommunity {
                id,
                kind,
                name,
                categories,
            });
        }
    }
    tx.rollback().await?;
    Ok(out)
}

/// Quyền quản trị, rồi giữ khóa chuyên mục của cộng đồng tới hết transaction (tên không trùng, luôn còn ít nhất một chuyên mục).
async fn category_admin(
    tx: &mut Transaction<'_, Postgres>,
    user_id: Uuid,
    community_id: Uuid,
) -> Result<Actor, ServiceError> {
    let actor = actor_for(tx, user_id, community_id).await?;
    if !can(&actor, Action::Read, &open_target()) {
        return Err(ServiceError::NotFound);
    }
    if !can(&actor, Action::Administer, &open_target()) {
        return Err(ServiceError::Forbidden);
    }
    // UNIQUE không bắt được trùng khi parent_id NULL ⇒ tuần tự hóa theo community và kiểm ở ứng dụng.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('category:' || $1::text, 0))")
        .bind(community_id)
        .execute(&mut **tx)
        .await?;
    Ok(actor)
}

fn check_category<'a>(name: &'a str, posting: &str) -> Result<&'a str, ServiceError> {
    let name = name.trim();
    if !(1..=60).contains(&name.chars().count()) || name.chars().any(char::is_control) {
        return Err(ServiceError::Invalid(
            "Tên chuyên mục phải từ 1 đến 60 ký tự",
        ));
    }
    if !["everyone", "experts", "staff"].contains(&posting) {
        return Err(ServiceError::Invalid("posting ∈ everyone|experts|staff"));
    }
    Ok(name)
}

async fn category_name_free(
    tx: &mut Transaction<'_, Postgres>,
    community_id: Uuid,
    name: &str,
    except: Option<Uuid>,
) -> Result<(), ServiceError> {
    let taken: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM categories WHERE community_id = $1 AND lower(name) = lower($2) AND id IS DISTINCT FROM $3)").bind(community_id).bind(name).bind(except).fetch_one(&mut **tx).await?;
    if taken {
        return Err(ServiceError::Conflict("Đã có chuyên mục tên này"));
    }
    Ok(())
}

fn posting_label(posting: &str) -> &'static str {
    match posting {
        "staff" => "điều hành và quản trị",
        "experts" => "chuyên gia trở lên",
        _ => "mọi thành viên",
    }
}

/// `slug` không bắt buộc: giao diện chỉ hỏi tên.
pub async fn create_category(
    db: &Db,
    user_id: Uuid,
    community_id: Uuid,
    slug: Option<&str>,
    name: &str,
    parent_id: Option<Uuid>,
    posting: &str,
) -> Result<CategoryView, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let actor = category_admin(&mut tx, user_id, community_id).await?;
    let name = check_category(name, posting)?;
    let id = Uuid::now_v7();
    let slug = slug.map_or_else(|| id.simple().to_string(), |s| s.trim().to_string());
    if !valid_slug(&slug) {
        return Err(ServiceError::Invalid("Slug a-z/0-9/gạch ngang"));
    }
    if let Some(pid) = parent_id {
        let ok: Option<Option<Uuid>> = sqlx::query_scalar(
            "SELECT parent_id FROM categories WHERE id = $1 AND community_id = $2",
        )
        .bind(pid)
        .bind(community_id)
        .fetch_optional(&mut *tx)
        .await?;
        match ok {
            None => {
                return Err(ServiceError::Invalid(
                    "Category cha không tồn tại trong cộng đồng này",
                ));
            }
            Some(Some(_)) => return Err(ServiceError::Invalid("Category chỉ có tối đa 2 cấp")),
            Some(None) => {}
        }
    }
    category_name_free(&mut tx, community_id, name, None).await?;
    let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM categories WHERE community_id = $1 AND parent_id IS NOT DISTINCT FROM $2 AND slug = $3)").bind(community_id).bind(parent_id).bind(&slug).fetch_one(&mut *tx).await?;
    if exists {
        return Err(ServiceError::Conflict("Category đã tồn tại"));
    }
    let position: i32 = sqlx::query_scalar(
        "SELECT COALESCE(MAX(position), 0) + 1 FROM categories WHERE community_id = $1",
    )
    .bind(community_id)
    .fetch_one(&mut *tx)
    .await?;
    sqlx::query("INSERT INTO categories(id, community_id, parent_id, slug, name, position, posting) VALUES ($1,$2,$3,$4,$5,$6,$7)").bind(id).bind(community_id).bind(parent_id).bind(&slug).bind(name).bind(position).bind(posting).execute(&mut *tx).await?;
    let what = format!(
        "Tạo chuyên mục \"{name}\", {} được đăng",
        posting_label(posting)
    );
    category_log(&mut tx, community_id, user_id, id, &what).await?;
    tx.commit().await?;
    Ok(CategoryView {
        id,
        parent_id,
        slug,
        name: name.into(),
        position,
        can_post: can_post(&actor, posting),
        posting: posting.into(),
    })
}

async fn category_log(
    tx: &mut Transaction<'_, Postgres>,
    community_id: Uuid,
    user_id: Uuid,
    id: Uuid,
    what: &str,
) -> Result<(), ServiceError> {
    modlog(
        tx,
        community_id,
        user_id,
        "setting_change",
        "category",
        id,
        what,
    )
    .await
}

async fn community_of_category(
    tx: &mut Transaction<'_, Postgres>,
    id: Uuid,
) -> Result<Uuid, ServiceError> {
    sqlx::query_scalar("SELECT community_id FROM categories WHERE id = $1")
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(ServiceError::NotFound)
}

/// Đổi tên và/hoặc ai được đăng. Bài đã có giữ nguyên.
pub async fn update_category(
    db: &Db,
    user_id: Uuid,
    id: Uuid,
    name: Option<&str>,
    posting: Option<&str>,
) -> Result<CategoryView, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let community_id = community_of_category(&mut tx, id).await?;
    let actor = category_admin(&mut tx, user_id, community_id).await?;
    let old: CategoryView = sqlx::query_as(
        "SELECT id, parent_id, slug, name, position, posting FROM categories WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ServiceError::NotFound)?;
    let posting = posting.unwrap_or(&old.posting);
    let name = check_category(name.unwrap_or(&old.name), posting)?;
    category_name_free(&mut tx, community_id, name, Some(id)).await?;
    if name != old.name || posting != old.posting {
        sqlx::query("UPDATE categories SET name = $2, posting = $3 WHERE id = $1")
            .bind(id)
            .bind(name)
            .bind(posting)
            .execute(&mut *tx)
            .await?;
        let what = format!(
            "Sửa chuyên mục \"{}\" thành \"{name}\", {} được đăng",
            old.name,
            posting_label(posting)
        );
        category_log(&mut tx, community_id, user_id, id, &what).await?;
    }
    tx.commit().await?;
    Ok(CategoryView {
        name: name.into(),
        can_post: can_post(&actor, posting),
        posting: posting.into(),
        ..old
    })
}

/// Chỉ xóa được chuyên mục chưa từng có bài (kể cả bài đã gỡ hay chờ duyệt) và không phải chuyên mục cuối cùng.
pub async fn delete_category(db: &Db, user_id: Uuid, id: Uuid) -> Result<(), ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let community_id = community_of_category(&mut tx, id).await?;
    category_admin(&mut tx, user_id, community_id).await?;
    let last: bool = sqlx::query_scalar(
        "SELECT NOT EXISTS (SELECT 1 FROM categories WHERE community_id = $1 AND id <> $2)",
    )
    .bind(community_id)
    .bind(id)
    .fetch_one(&mut *tx)
    .await?;
    if last {
        return Err(ServiceError::Conflict("Phải còn ít nhất một chuyên mục"));
    }
    // Khóa ngoại quyết định, không đếm: RLS có thể che bớt bài với người xóa.
    let name: Option<String> =
        sqlx::query_scalar("DELETE FROM categories WHERE id = $1 RETURNING name")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await
            .map_err(|e| match &e {
                sqlx::Error::Database(d) if d.is_foreign_key_violation() => ServiceError::Conflict(
                    "Chuyên mục đã có bài hoặc chuyên mục con nên không xóa được",
                ),
                _ => e.into(),
            })?;
    let name = name.ok_or(ServiceError::NotFound)?;
    category_log(
        &mut tx,
        community_id,
        user_id,
        id,
        &format!("Xóa chuyên mục \"{name}\""),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

// ---------- Topic ----------

fn check_topic_title(t: &str) -> Result<&str, ServiceError> {
    let t = t.trim();
    if !(TOPIC_TITLE_MIN..=TOPIC_TITLE_MAX).contains(&t.chars().count()) {
        return Err(ServiceError::Invalid("Tiêu đề phải từ 6 đến 200 ký tự"));
    }
    Ok(t)
}

pub async fn create_topic(
    db: &Db,
    user_id: Uuid,
    category_id: Uuid,
    title: &str,
    body_md: &str,
    idem: Option<&str>,
) -> Result<Created, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let cat: Option<(Uuid, String)> =
        sqlx::query_as("SELECT community_id, posting FROM categories WHERE id = $1")
            .bind(category_id)
            .fetch_optional(&mut *tx)
            .await?;
    let (community_id, posting) = cat.ok_or(ServiceError::NotFound)?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    if !can(&actor, Action::Read, &open_target()) {
        return Err(ServiceError::NotFound);
    }
    if !can(&actor, Action::Create, &open_target()) || !can_post_in_category(&actor, &posting) {
        return Err(ServiceError::Forbidden);
    }
    let title = check_topic_title(title)?;
    check_body(body_md, 1)?;
    if let Some(key) = idem {
        let hash = request_hash(&["create_topic", &category_id.to_string(), title, body_md]);
        if let Begin::Replay(v) = idem_begin(&mut tx, user_id, key, &hash).await? {
            return Ok(Created {
                view: v,
                replayed: true,
            });
        }
    }
    let id = Uuid::now_v7();
    let pid = Uuid::now_v7();
    let pending =
        crate::moderation::needs_premod(&mut tx, &actor, community_id, user_id, Some(category_id))
            .await?;
    sqlx::query("INSERT INTO topics(id, community_id, category_id, author_id, title, post_count, status) VALUES ($1,$2,$3,$4,$5,1,$6)").bind(id).bind(community_id).bind(category_id).bind(user_id).bind(title).bind(if pending { "pending" } else { "open" }).execute(&mut *tx).await?;
    let html =
        crate::attachments::render(&mut tx, user_id, community_id, "post", pid, body_md).await?;
    sqlx::query("INSERT INTO posts(id, topic_id, community_id, post_number, author_id, body_md, body_html, status) VALUES ($1,$2,$3,1,$4,$5,$6,$7)").bind(pid).bind(id).bind(community_id).bind(user_id).bind(body_md).bind(html).bind(if pending { "pending" } else { "visible" }).execute(&mut *tx).await?;
    sqlx::query("INSERT INTO content_revisions(post_id, editor_id, body_md) VALUES ($1,$2,$3)")
        .bind(pid)
        .bind(user_id)
        .bind(body_md)
        .execute(&mut *tx)
        .await?;
    if pending {
        crate::moderation::submit_premod(&mut tx, community_id, crate::moderation::Kind::Topic, id)
            .await?;
    } else {
        outbox::enqueue(
            &mut tx,
            "topic.created",
            &serde_json::json!({ "topic_id": id, "community_id": community_id, "author_id": user_id }),
        )
        .await?;
    }
    let view: TopicView = sqlx::query_as(&format!("{T_VIEW_SQL} WHERE t.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let view = ser(view)?;
    if let Some(key) = idem {
        idem_finish(&mut tx, user_id, key, &view).await?;
    }
    tx.commit().await?;
    Ok(Created {
        view,
        replayed: false,
    })
}

fn encode_cursor(pinned: bool, ts: &str, id: Uuid) -> String {
    URL_SAFE_NO_PAD.encode(format!("{}|{ts}|{id}", u8::from(pinned)))
}

fn decode_cursor(c: &str) -> Result<(bool, String, Uuid), ServiceError> {
    let bad = || ServiceError::Invalid("cursor không hợp lệ");
    let raw =
        String::from_utf8(URL_SAFE_NO_PAD.decode(c).map_err(|_| bad())?).map_err(|_| bad())?;
    let mut it = raw.splitn(3, '|');
    let (p, ts, id) = (
        it.next().ok_or_else(bad)?,
        it.next().ok_or_else(bad)?,
        it.next().ok_or_else(bad)?,
    );
    if ts.len() > 40
        || !ts
            .chars()
            .all(|c| c.is_ascii_digit() || "-: .+".contains(c))
        || !(p == "0" || p == "1")
    {
        return Err(bad());
    }
    Ok((p == "1", ts.to_string(), id.parse().map_err(|_| bad())?))
}

/// Topic ghim trước, rồi mới hoạt động nhất; keyset trên (pinned, last_post_at, id).
pub async fn list_topics(
    db: &Db,
    user_id: Uuid,
    community_id: Uuid,
    category_id: Option<Uuid>,
    cursor: Option<&str>,
    limit: Option<i64>,
) -> Result<TopicPage, ServiceError> {
    let limit = limit.unwrap_or(PAGE_DEFAULT).clamp(1, PAGE_MAX);
    let cur = cursor.map(decode_cursor).transpose()?;
    let mut tx = db.begin_as(user_id).await?;
    let actor = actor_for(&mut tx, user_id, community_id).await?;
    if !can(&actor, Action::Read, &open_target()) {
        return Err(ServiceError::NotFound);
    }
    let (cp, cts, cid) = match &cur {
        Some((p, t, i)) => (Some(*p), Some(t.as_str()), Some(*i)),
        None => (None, None, None),
    };
    let mut rows: Vec<TopicSummary> = sqlx::query_as(
        "SELECT t.id, t.category_id, t.author_id, u.display_name AS author_name, t.title, t.status, t.pinned, t.post_count,
                t.last_post_at::text AS last_post_at, t.created_at::text AS created_at
         FROM topics t JOIN users u ON u.id = t.author_id
         WHERE t.community_id = $1 AND t.status IN ('open','closed','archived')
           AND ($2::uuid IS NULL OR t.category_id = $2)
           AND ($3::boolean IS NULL OR (t.pinned, t.last_post_at, t.id) < ($3::boolean, $4::text::timestamptz, $5::uuid))
         ORDER BY t.pinned DESC, t.last_post_at DESC, t.id DESC LIMIT $6",
    )
    .bind(community_id)
    .bind(category_id)
    .bind(cp)
    .bind(cts)
    .bind(cid)
    .bind(limit + 1)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    let next_cursor = if rows.len() as i64 > limit {
        rows.truncate(limit as usize);
        rows.last()
            .map(|t| encode_cursor(t.pinned, &t.last_post_at, t.id))
    } else {
        None
    };
    Ok(TopicPage {
        items: rows,
        next_cursor,
    })
}

async fn load_topic(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    id: Uuid,
) -> Result<(TopicView, domain::policy::Actor, Target), ServiceError> {
    let view: TopicView = sqlx::query_as(&format!("{T_VIEW_SQL} WHERE t.id = $1"))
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

pub async fn get_topic(db: &Db, user_id: Uuid, id: Uuid) -> Result<TopicView, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let (v, _, _) = load_topic(&mut tx, user_id, id).await?;
    tx.rollback().await?;
    Ok(v)
}

/// Staff: ghim/bỏ ghim, đóng/mở lại. Bắt buộc có lý do; mọi thay đổi được ghi modlog.
pub async fn moderate_topic(
    db: &Db,
    user_id: Uuid,
    id: Uuid,
    pinned: Option<bool>,
    status: Option<&str>,
    reason: Option<&str>,
) -> Result<TopicView, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let (view, actor, target) = load_topic(&mut tx, user_id, id).await?;
    if !can(&actor, Action::Moderate, &target) {
        return Err(ServiceError::Forbidden);
    }
    if pinned.is_none() && status.is_none() {
        return Err(ServiceError::Invalid("Không có gì để cập nhật"));
    }
    if let Some(s) = status
        && !(s == "open" || s == "closed")
    {
        return Err(ServiceError::Invalid("status chỉ nhận open hoặc closed"));
    }
    let reason = require_reason(reason)?;
    let locked: Option<(String, bool)> =
        sqlx::query_as("SELECT status, pinned FROM topics WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let (cur_status, cur_pinned) = locked.ok_or(ServiceError::NotFound)?;
    if !matches!(cur_status.as_str(), "open" | "closed") {
        return Err(ServiceError::Conflict(
            "Chỉ đóng/mở lại topic đang open hoặc closed",
        ));
    }
    if let Some(p) = pinned
        && p != cur_pinned
    {
        sqlx::query("UPDATE topics SET pinned = $2 WHERE id = $1")
            .bind(id)
            .bind(p)
            .execute(&mut *tx)
            .await?;
        modlog(
            &mut tx,
            view.community_id,
            user_id,
            if p { "pin" } else { "unpin" },
            "topic",
            id,
            reason,
        )
        .await?;
    }
    if let Some(s) = status
        && s != cur_status
    {
        sqlx::query("UPDATE topics SET status = $2 WHERE id = $1")
            .bind(id)
            .bind(s)
            .execute(&mut *tx)
            .await?;
        modlog(
            &mut tx,
            view.community_id,
            user_id,
            if s == "closed" { "close" } else { "reopen" },
            "topic",
            id,
            reason,
        )
        .await?;
    }
    let out: TopicView = sqlx::query_as(&format!("{T_VIEW_SQL} WHERE t.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(out)
}

// ---------- Post ----------

pub async fn list_posts(
    db: &Db,
    user_id: Uuid,
    topic_id: Uuid,
    after: Option<i32>,
    limit: Option<i64>,
) -> Result<PostPage, ServiceError> {
    let limit = limit.unwrap_or(50).clamp(1, 100);
    let mut tx = db.begin_as(user_id).await?;
    let (_, actor, _) = load_topic(&mut tx, user_id, topic_id).await?;
    // Lọc quyền theo từng post nên phân trang theo post_number, đọc dư để biết còn trang sau.
    let rows: Vec<PostView> = sqlx::query_as(&format!(
        "{P_VIEW_SQL} WHERE p.topic_id = $1 AND p.post_number > $2 ORDER BY p.post_number LIMIT $3"
    ))
    .bind(topic_id)
    .bind(after.unwrap_or(0))
    .bind(limit + 1)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    let more = rows.len() as i64 > limit;
    let rows: Vec<PostView> = rows.into_iter().take(limit as usize).collect();
    let next_after = if more {
        rows.last().map(|p| p.post_number)
    } else {
        None
    };
    let items = rows
        .into_iter()
        .filter(|p| {
            can(
                &actor,
                Action::Read,
                &Target {
                    status: post_status(&p.status),
                    is_author: p.author_id == user_id,
                },
            )
        })
        .collect();
    Ok(PostPage { items, next_after })
}

fn post_status(s: &str) -> ContentStatus {
    match s {
        "visible" => ContentStatus::Open,
        "pending" => ContentStatus::Pending,
        "hidden" => ContentStatus::Hidden,
        _ => ContentStatus::Deleted, // removed | deleted
    }
}

pub async fn create_post(
    db: &Db,
    user_id: Uuid,
    topic_id: Uuid,
    body_md: &str,
    reply_to: Option<i32>,
    idem: Option<&str>,
) -> Result<Created, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let (view, actor, target) = load_topic(&mut tx, user_id, topic_id).await?;
    if !can(&actor, Action::Create, &open_target()) {
        return Err(ServiceError::Forbidden);
    }
    // Topic đóng từ chối post (trừ staff); lưu trữ/ẩn/xóa thì không ai đăng được.
    let staff = can(&actor, Action::Moderate, &target);
    let postable = view.status == "open" || (view.status == "closed" && staff);
    if !postable {
        return Err(ServiceError::Forbidden);
    }
    check_body(body_md, 1)?;
    if let Some(r) = reply_to
        && r < 1
    {
        return Err(ServiceError::Invalid("reply_to_post_number không hợp lệ"));
    }
    if let Some(key) = idem {
        let hash = request_hash(&[
            "create_post",
            &topic_id.to_string(),
            body_md,
            &reply_to.map(|r| r.to_string()).unwrap_or_default(),
        ]);
        if let Begin::Replay(v) = idem_begin(&mut tx, user_id, key, &hash).await? {
            return Ok(Created {
                view: v,
                replayed: true,
            });
        }
    }
    // Khóa hàng topic: post_number = post_count + 1 được cấp tuần tự, liên tục dưới ghi đồng thời.
    let locked: Option<(String, i32)> =
        sqlx::query_as("SELECT status, post_count FROM topics WHERE id = $1 FOR UPDATE")
            .bind(topic_id)
            .fetch_optional(&mut *tx)
            .await?;
    let (lstatus, count) = locked.ok_or(ServiceError::NotFound)?;
    if lstatus != view.status {
        return Err(ServiceError::Conflict(
            "Topic vừa thay đổi trạng thái, vui lòng tải lại",
        ));
    }
    let number = count + 1;
    if let Some(r) = reply_to {
        let exists: bool = sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM posts WHERE topic_id = $1 AND post_number = $2 AND status = 'visible')").bind(topic_id).bind(r).fetch_one(&mut *tx).await?;
        if !exists {
            return Err(ServiceError::Invalid("Post được trả lời không tồn tại"));
        }
    }
    let id = Uuid::now_v7();
    let pending = crate::moderation::needs_premod(
        &mut tx,
        &actor,
        view.community_id,
        user_id,
        Some(view.category_id),
    )
    .await?;
    // Bài chờ duyệt vẫn giữ số thứ tự (post_number liên tục) nhưng không đẩy topic lên đầu.
    sqlx::query("UPDATE topics SET post_count = $2, last_post_at = CASE WHEN $3 THEN last_post_at ELSE now() END WHERE id = $1")
        .bind(topic_id)
        .bind(number)
        .bind(pending)
        .execute(&mut *tx)
        .await?;
    let html = crate::attachments::render(&mut tx, user_id, view.community_id, "post", id, body_md)
        .await?;
    sqlx::query("INSERT INTO posts(id, topic_id, community_id, post_number, reply_to_post_number, author_id, body_md, body_html, status) VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9)")
        .bind(id)
        .bind(topic_id)
        .bind(view.community_id)
        .bind(number)
        .bind(reply_to)
        .bind(user_id)
        .bind(body_md)
        .bind(html)
        .bind(if pending { "pending" } else { "visible" })
        .execute(&mut *tx)
        .await?;
    sqlx::query("INSERT INTO content_revisions(post_id, editor_id, body_md) VALUES ($1,$2,$3)")
        .bind(id)
        .bind(user_id)
        .bind(body_md)
        .execute(&mut *tx)
        .await?;
    if pending {
        crate::moderation::submit_premod(
            &mut tx,
            view.community_id,
            crate::moderation::Kind::Post,
            id,
        )
        .await?;
    } else {
        outbox::enqueue(&mut tx, "post.created", &serde_json::json!({ "post_id": id, "topic_id": topic_id, "post_number": number, "reply_to_post_number": reply_to, "community_id": view.community_id, "author_id": user_id })).await?;
    }
    let out: PostView = sqlx::query_as(&format!("{P_VIEW_SQL} WHERE p.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    let out = ser(out)?;
    if let Some(key) = idem {
        idem_finish(&mut tx, user_id, key, &out).await?;
    }
    tx.commit().await?;
    Ok(Created {
        view: out,
        replayed: false,
    })
}

async fn load_post(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    id: Uuid,
) -> Result<(PostView, Uuid, domain::policy::Actor, Target), ServiceError> {
    let view: PostView = sqlx::query_as(&format!("{P_VIEW_SQL} WHERE p.id = $1"))
        .bind(id)
        .fetch_optional(&mut **tx)
        .await?
        .ok_or(ServiceError::NotFound)?;
    let community_id: Uuid = sqlx::query_scalar("SELECT community_id FROM posts WHERE id = $1")
        .bind(id)
        .fetch_one(&mut **tx)
        .await?;
    let actor = actor_for(tx, user_id, community_id).await?;
    let target = Target {
        status: post_status(&view.status),
        is_author: view.author_id == user_id,
    };
    if !can(&actor, Action::Read, &target) {
        return Err(ServiceError::NotFound);
    }
    Ok((view, community_id, actor, target))
}

/// Lỗi `NotFound` nếu người dùng không xem được nội dung này (dùng khi tải tệp đính kèm).
pub(crate) async fn check_readable(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    user_id: Uuid,
    id: Uuid,
) -> Result<(), ServiceError> {
    let (view, _, _, _) = load_post(tx, user_id, id).await?;
    load_topic(tx, user_id, view.topic_id).await?;
    Ok(())
}

pub async fn update_post(
    db: &Db,
    user_id: Uuid,
    id: Uuid,
    body_md: &str,
) -> Result<PostView, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let (view, community_id, actor, target) = load_post(&mut tx, user_id, id).await?;
    authorize_edit(&actor, &target)?;
    check_body(body_md, 1)?;
    let old: String = sqlx::query_scalar("SELECT body_md FROM posts WHERE id = $1")
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    if old == body_md {
        return Ok(view);
    }
    let html =
        crate::attachments::rerender(&mut tx, user_id, community_id, "post", id, body_md).await?;
    let n = sqlx::query("UPDATE posts SET body_md = $2, body_html = $3, updated_at = now() WHERE id = $1 AND status = $4").bind(id).bind(body_md).bind(html).bind(&view.status).execute(&mut *tx).await?.rows_affected();
    if n != 1 {
        return Err(ServiceError::Conflict(
            "Nội dung vừa thay đổi, vui lòng tải lại",
        ));
    }
    sqlx::query("INSERT INTO content_revisions(post_id, editor_id, body_md) VALUES ($1,$2,$3)")
        .bind(id)
        .bind(user_id)
        .bind(body_md)
        .execute(&mut *tx)
        .await?;
    let out: PostView = sqlx::query_as(&format!("{P_VIEW_SQL} WHERE p.id = $1"))
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(out)
}

/// Tác giả xóa ⇒ `deleted`; staff xóa bài người khác ⇒ `removed` (kèm lý do, modlog). Hai trạng thái tách biệt.
pub async fn delete_post(
    db: &Db,
    user_id: Uuid,
    id: Uuid,
    reason: Option<&str>,
) -> Result<(), ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let (view, community_id, actor, target) = load_post(&mut tx, user_id, id).await?;
    let staff = authorize_delete(&actor, &target, false)?;
    let reason = if staff {
        Some(require_reason(reason)?)
    } else {
        None
    };
    if matches!(view.status.as_str(), "deleted" | "removed") {
        return Ok(());
    }
    let new_status = if staff { "removed" } else { "deleted" };
    let n = sqlx::query(
        "UPDATE posts SET status = $3, updated_at = now() WHERE id = $1 AND status = $2",
    )
    .bind(id)
    .bind(&view.status)
    .bind(new_status)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n != 1 {
        return Err(ServiceError::Conflict(
            "Nội dung vừa thay đổi, vui lòng tải lại",
        ));
    }
    if let Some(r) = reason {
        modlog(&mut tx, community_id, user_id, "remove", "post", id, r).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn post_revisions(
    db: &Db,
    user_id: Uuid,
    id: Uuid,
) -> Result<Vec<RevisionView>, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    load_post(&mut tx, user_id, id).await?;
    let rows = sqlx::query_as::<_, RevisionView>("SELECT r.id, r.editor_id, u.display_name AS editor_name, r.title, r.body_md, r.created_at::text AS created_at FROM content_revisions r JOIN users u ON u.id = r.editor_id WHERE r.post_id = $1 AND r.state = 'applied' ORDER BY r.id").bind(id).fetch_all(&mut *tx).await?;
    tx.rollback().await?;
    Ok(rows)
}

// ---------- Like & bookmark ----------

#[derive(Debug, Clone, Copy, Serialize, utoipa::ToSchema)]
pub struct LikeResult {
    pub like_count: i32,
    pub liked: bool,
}

pub async fn set_like(
    db: &Db,
    user_id: Uuid,
    post_id: Uuid,
    on: bool,
) -> Result<LikeResult, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    let (view, _, actor, target) = load_post(&mut tx, user_id, post_id).await?;
    if view.status != "visible" {
        return Err(ServiceError::Forbidden);
    }
    if on && !can_vote(&actor, 1, target.is_author) {
        return Err(ServiceError::Forbidden);
    }
    if !on && !can(&actor, Action::Read, &target) {
        return Err(ServiceError::Forbidden);
    }
    // Chỉ điều chỉnh bộ đếm khi bảng like thực sự đổi ⇒ đúng dưới ghi đồng thời mà không cần khóa.
    let changed = if on {
        sqlx::query(
            "INSERT INTO post_likes(user_id, post_id) VALUES ($1,$2) ON CONFLICT DO NOTHING",
        )
        .bind(user_id)
        .bind(post_id)
        .execute(&mut *tx)
        .await?
        .rows_affected()
    } else {
        sqlx::query("DELETE FROM post_likes WHERE user_id = $1 AND post_id = $2")
            .bind(user_id)
            .bind(post_id)
            .execute(&mut *tx)
            .await?
            .rows_affected()
    };
    let delta: i32 = if on { 1 } else { -1 };
    let count: i32 = if changed == 1 {
        sqlx::query_scalar(
            "UPDATE posts SET like_count = like_count + $2 WHERE id = $1 RETURNING like_count",
        )
        .bind(post_id)
        .bind(delta)
        .fetch_one(&mut *tx)
        .await?
    } else {
        sqlx::query_scalar("SELECT like_count FROM posts WHERE id = $1")
            .bind(post_id)
            .fetch_one(&mut *tx)
            .await?
    };
    tx.commit().await?;
    Ok(LikeResult {
        like_count: count,
        liked: on,
    })
}

pub async fn set_bookmark(
    db: &Db,
    user_id: Uuid,
    topic_id: Uuid,
    on: bool,
) -> Result<bool, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    load_topic(&mut tx, user_id, topic_id).await?;
    if on {
        sqlx::query(
            "INSERT INTO bookmarks(user_id, topic_id) VALUES ($1,$2) ON CONFLICT DO NOTHING",
        )
        .bind(user_id)
        .bind(topic_id)
        .execute(&mut *tx)
        .await?;
    } else {
        sqlx::query("DELETE FROM bookmarks WHERE user_id = $1 AND topic_id = $2")
            .bind(user_id)
            .bind(topic_id)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    Ok(on)
}

#[derive(Debug, Clone, Serialize, utoipa::ToSchema)]
pub struct TopicState {
    pub bookmarked: bool,
    pub liked_post_ids: Vec<Uuid>,
}

pub async fn topic_state(
    db: &Db,
    user_id: Uuid,
    topic_id: Uuid,
) -> Result<TopicState, ServiceError> {
    let mut tx = db.begin_as(user_id).await?;
    load_topic(&mut tx, user_id, topic_id).await?;
    let bookmarked: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM bookmarks WHERE user_id = $1 AND topic_id = $2)",
    )
    .bind(user_id)
    .bind(topic_id)
    .fetch_one(&mut *tx)
    .await?;
    let liked: Vec<Uuid> = sqlx::query_scalar("SELECT l.post_id FROM post_likes l JOIN posts p ON p.id = l.post_id WHERE l.user_id = $1 AND p.topic_id = $2").bind(user_id).bind(topic_id).fetch_all(&mut *tx).await?;
    tx.rollback().await?;
    Ok(TopicState {
        bookmarked,
        liked_post_ids: liked,
    })
}
