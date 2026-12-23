//! Tệp đính kèm: tạo, gắn vào nội dung khi đăng/sửa, kiểm quyền tải, dọn tệp không còn dùng.
//! Nội dung tham chiếu tệp trong Markdown (`attachment:<id>`). Nội dung tệp trên đĩa do crate api đọc/ghi.
use std::path::{Path, PathBuf};

use domain::policy::{Action, ContentStatus, Target, can, is_staff};
use serde::Serialize;
use sha2::{Digest, Sha256};
use sqlx::{PgPool, Postgres, Transaction};
use store::Db;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    common::actor_for,
    markdown::{self, Attached},
    media::Media,
    qa::ServiceError,
};

/// Số tệp tối đa trong một bài hoặc một tin.
pub const MAX_PER_ITEM: usize = 10;
/// Tệp bị bỏ khỏi bài, hoặc thuộc bài đã xóa: giữ thêm để khôi phục và để người duyệt xem lại.
const KEEP_DAYS: i32 = 30;

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct AttachmentView {
    pub id: Uuid,
    /// `image` | `pdf`
    pub kind: String,
    pub name: String,
    pub mime: String,
    pub size_bytes: i32,
    pub width: Option<i32>,
    pub height: Option<i32>,
    /// `clean` = tải được. `pending` = đang chờ quét virus. `infected` | `encrypted` | `unscannable` = bị chặn.
    pub scan: String,
}
const COLS: &str = "id, kind, name, mime, size_bytes, width, height, scan";

/// Nơi lưu tệp `id`: `dir/<2 ký tự cuối>/<id>`. Hai ký tự cuối là phần ngẫu nhiên của UUIDv7 (phần đầu là thời gian, sẽ dồn
/// vào một thư mục).
pub fn path(dir: &Path, id: Uuid) -> PathBuf {
    let name = id.simple().to_string();
    dir.join(&name[30..]).join(name)
}

/// Kiểm trước khi nhận dữ liệu: phải là người được đăng bài trong cộng đồng.
pub async fn authorize_upload(db: &Db, user: Uuid, community: Uuid) -> Result<(), ServiceError> {
    let mut tx = db.begin_as(user).await?;
    may_post(&mut tx, user, community).await
}

async fn may_post(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    community: Uuid,
) -> Result<(), ServiceError> {
    let actor = actor_for(tx, user, community).await?;
    let open = Target {
        status: ContentStatus::Open,
        is_author: true,
    };
    if !can(&actor, Action::Read, &open) {
        return Err(ServiceError::NotFound);
    }
    if !can(&actor, Action::Create, &open) {
        return Err(ServiceError::Forbidden);
    }
    Ok(())
}

/// Ghi nhận tệp đã nằm trên đĩa với tên `id`. Lỗi ⇒ người gọi phải xóa tệp.
pub async fn create(
    db: &Db,
    user: Uuid,
    community: Uuid,
    id: Uuid,
    m: &Media,
    quota: i64,
) -> Result<AttachmentView, ServiceError> {
    let size = i32::try_from(m.data.len()).map_err(|_| ServiceError::Invalid("Tệp quá lớn"))?;
    let mut tx = db.begin_as(user).await?;
    // Các lần tải lên của cùng một người xếp hàng ở đây, nên tổng dung lượng không bao giờ vượt hạn mức.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtextextended('attachments:' || $1::text, 0))")
        .bind(user)
        .execute(&mut *tx)
        .await?;
    may_post(&mut tx, user, community).await?; // quyền có thể đã đổi trong lúc tải lên
    let used: i64 = sqlx::query_scalar(
        "SELECT COALESCE(sum(size_bytes), 0)::bigint FROM attachments WHERE uploader_id = $1 AND NOT file_gone",
    )
    .bind(user)
    .fetch_one(&mut *tx)
    .await?;
    if used + i64::from(size) > quota {
        return Err(ServiceError::Conflict(
            "Bạn đã dùng hết dung lượng tệp đính kèm. Tệp đã xóa được tính thêm 30 ngày",
        ));
    }
    let v = sqlx::query_as(&format!(
        "INSERT INTO attachments(id, community_id, uploader_id, kind, mime, name, size_bytes, width, height, sha256, scan)
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11) RETURNING {COLS}"
    ))
    .bind(id)
    .bind(community)
    .bind(user)
    .bind(m.kind)
    .bind(m.mime)
    .bind(&m.name)
    .bind(size)
    .bind(m.width)
    .bind(m.height)
    .bind(Sha256::digest(&m.data).as_slice())
    // Ảnh vừa được mã hóa lại từ các điểm ảnh; PDF giữ nguyên byte nên phải quét.
    .bind(if m.kind == "image" { "clean" } else { "pending" })
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(v)
}

/// Người tải lên bỏ tệp chưa đăng. Tệp đã gắn vào bài thì sửa bài để bỏ.
pub async fn delete(db: &Db, user: Uuid, id: Uuid) -> Result<(), ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let n = sqlx::query(
        "DELETE FROM attachments WHERE id = $1 AND uploader_id = $2 AND target_id IS NULL",
    )
    .bind(id)
    .bind(user)
    .execute(&mut *tx)
    .await?
    .rows_affected();
    if n == 0 {
        return Err(ServiceError::NotFound);
    }
    tx.commit().await?;
    Ok(())
}

#[derive(sqlx::FromRow)]
struct LinkRow {
    #[sqlx(flatten)]
    file: Attached,
    ok: bool,
    blocked: bool,
}

/// Sinh HTML cho nội dung và gắn các tệp được tham chiếu vào nội dung đó, trong cùng transaction với việc ghi nội dung.
/// Chỉ nhận tệp chưa đăng của chính `user`, hoặc tệp vốn đã thuộc nội dung này.
pub(crate) async fn render(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    community: Uuid,
    kind: &'static str,
    target: Uuid,
    md: &str,
) -> Result<String, ServiceError> {
    let ids = markdown::file_refs(md);
    if ids.len() > MAX_PER_ITEM {
        return Err(ServiceError::Invalid("Tối đa 10 tệp trong một bài"));
    }
    if ids.is_empty() {
        return Ok(markdown::render(md));
    }
    let rows: Vec<LinkRow> = sqlx::query_as(
        "SELECT id, kind, name, size_bytes, width, height,
                COALESCE(target_kind = $3 AND target_id = $4, uploader_id = $5 AND purge_after > now()) AS ok,
                scan NOT IN ('pending','clean') AND target_id IS NULL AS blocked
         FROM attachments WHERE id = ANY($1) AND community_id = $2 ORDER BY id FOR UPDATE",
    )
    .bind(&ids)
    .bind(community)
    .bind(kind)
    .bind(target)
    .bind(user)
    .fetch_all(&mut **tx)
    .await?;
    if rows.len() != ids.len() || rows.iter().any(|r| !r.ok) {
        return Err(ServiceError::Invalid(
            "Có tệp đính kèm không dùng được (đã hết hạn hoặc không phải của bạn). Hãy bỏ tệp đó rồi tải lại",
        ));
    }
    if rows.iter().any(|r| r.blocked) {
        return Err(ServiceError::Invalid(
            "Có tệp PDF bị chặn khi kiểm tra an toàn. Hãy bỏ tệp đó rồi đăng lại",
        ));
    }
    sqlx::query("UPDATE attachments SET target_kind = $2, target_id = $3, detached = false, purge_after = NULL WHERE id = ANY($1)")
        .bind(&ids)
        .bind(kind)
        .bind(target)
        .execute(&mut **tx)
        .await?;
    let files: Vec<Attached> = rows.into_iter().map(|r| r.file).collect();
    Ok(markdown::render_with(md, &files))
}

/// Như `render`, dùng khi sửa: tệp không còn được tham chiếu thì tách khỏi nội dung.
pub(crate) async fn rerender(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    community: Uuid,
    kind: &'static str,
    target: Uuid,
    md: &str,
) -> Result<String, ServiceError> {
    let html = render(tx, user, community, kind, target, md).await?;
    sqlx::query(
        "UPDATE attachments SET detached = true, purge_after = now() + make_interval(days => $4)
         WHERE target_kind = $1 AND target_id = $2 AND NOT detached AND id <> ALL($3)",
    )
    .bind(kind)
    .bind(target)
    .bind(markdown::file_refs(md))
    .bind(KEEP_DAYS)
    .execute(&mut **tx)
    .await?;
    Ok(html)
}

#[derive(sqlx::FromRow)]
struct OpenRow {
    #[sqlx(flatten)]
    view: AttachmentView,
    community_id: Uuid,
    uploader_id: Uuid,
    target_kind: Option<String>,
    target_id: Option<Uuid>,
    detached: bool,
}

/// Quyền tải tệp = quyền xem nội dung chứa nó, kiểm lại ở mỗi lần tải. Mọi trường hợp không được xem đều là 404.
pub async fn authorize_download(
    db: &Db,
    user: Uuid,
    id: Uuid,
) -> Result<AttachmentView, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let r: OpenRow = sqlx::query_as(&format!(
        "SELECT {COLS}, community_id, uploader_id, target_kind, target_id, detached FROM attachments WHERE id = $1"
    ))
    .bind(id)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(ServiceError::NotFound)?;
    let actor = actor_for(&mut tx, user, r.community_id).await?;
    let own = Target {
        status: ContentStatus::Open,
        is_author: true,
    };
    if !can(&actor, Action::Read, &own) {
        return Err(ServiceError::NotFound); // hết quyền trong cộng đồng, kể cả với tệp của mình
    }
    let mine = r.uploader_id == user;
    match (r.target_kind.as_deref(), r.target_id) {
        (Some(kind), Some(t)) => {
            // Người tải lên cũng phải còn xem được nội dung (vd. bài đã bị gỡ thì tệp cũng không tải được nữa).
            match kind {
                "question" => crate::qa::check_readable(&mut tx, user, t).await?,
                "answer" => crate::answers::check_readable(&mut tx, user, t).await?,
                "post" => crate::forum::check_readable(&mut tx, user, t).await?,
                _ => crate::chat::check_readable(&mut tx, user, t).await?,
            }
            if r.detached && !mine && !is_staff(&actor) {
                return Err(ServiceError::NotFound);
            }
        }
        _ if mine => {}
        _ => return Err(ServiceError::NotFound),
    }
    // Sau khi kiểm quyền, để người ngoài không dò được trạng thái. Không có ngoại lệ cho tác giả hay quản trị.
    match r.view.scan.as_str() {
        "clean" => Ok(r.view),
        "pending" => Err(ServiceError::Conflict(
            "Tệp đang được kiểm tra an toàn, vui lòng thử lại sau ít phút",
        )),
        _ => Err(ServiceError::Conflict(
            "Tệp đã bị chặn khi kiểm tra an toàn",
        )),
    }
}

#[derive(Debug, Serialize, ToSchema, sqlx::FromRow)]
pub struct ScanState {
    pub id: Uuid,
    /// Như `AttachmentView.scan`.
    pub scan: String,
}

/// Trạng thái quét của các tệp mà RLS cho `user` thấy (của mình, hoặc trong nội dung thuộc cộng đồng của mình).
pub async fn scan_states(
    db: &Db,
    user: Uuid,
    ids: &[Uuid],
) -> Result<Vec<ScanState>, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let rows = sqlx::query_as("SELECT id, scan FROM attachments WHERE id = ANY($1)")
        .bind(ids)
        .fetch_all(&mut *tx)
        .await?;
    tx.rollback().await?;
    Ok(rows)
}

/// Tệp của các nội dung trong hàng đợi duyệt (gồm tệp tác giả vừa bỏ ra). Khóa: (loại, id nội dung); chủ đề dùng bài đầu tiên.
pub(crate) async fn for_review(
    tx: &mut Transaction<'_, Postgres>,
    ids: &[Uuid],
) -> Result<Vec<(Uuid, AttachmentView)>, ServiceError> {
    #[derive(sqlx::FromRow)]
    struct Row {
        item: Uuid,
        #[sqlx(flatten)]
        view: AttachmentView,
    }
    let rows: Vec<Row> = sqlx::query_as(&format!(
        "SELECT target_id AS item, {COLS} FROM attachments WHERE target_id = ANY($1)
         UNION ALL
         SELECT p.topic_id, a.id, a.kind, a.name, a.mime, a.size_bytes, a.width, a.height, a.scan
         FROM posts p JOIN attachments a ON a.target_kind = 'post' AND a.target_id = p.id
         WHERE p.topic_id = ANY($1) AND p.post_number = 1
         ORDER BY id"
    ))
    .bind(ids)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows.into_iter().map(|r| (r.item, r.view)).collect())
}

/// Nội dung chứa tệp `a` còn tồn tại (chưa bị xóa hoặc gỡ).
const ALIVE: &str = "CASE a.target_kind
  WHEN 'question' THEN EXISTS (SELECT 1 FROM questions q WHERE q.id = a.target_id AND q.status <> 'deleted')
  WHEN 'answer' THEN EXISTS (SELECT 1 FROM answers x JOIN questions q ON q.id = x.question_id
                             WHERE x.id = a.target_id AND x.status <> 'deleted' AND q.status <> 'deleted')
  WHEN 'post' THEN EXISTS (SELECT 1 FROM posts p JOIN topics t ON t.id = p.topic_id
                           WHERE p.id = a.target_id AND p.status NOT IN ('removed','deleted') AND t.status NOT IN ('removed','deleted'))
  ELSE EXISTS (SELECT 1 FROM chat_messages m WHERE m.uid = a.target_id AND m.status NOT IN ('removed','deleted')) END";

/// Một lượt dọn (role worker). Trả id các hàng vừa xóa để người gọi xóa tệp trên đĩa.
pub async fn sweep(worker: &PgPool, limit: i64) -> Result<Vec<Uuid>, sqlx::Error> {
    // Nội dung bị xóa ⇒ hẹn giờ dọn; được khôi phục trước hạn ⇒ hủy hẹn.
    sqlx::query(&format!(
        "UPDATE attachments a SET purge_after = now() + make_interval(days => $1)
         WHERE a.target_id IS NOT NULL AND a.purge_after IS NULL AND NOT ({ALIVE})"
    ))
    .bind(KEEP_DAYS)
    .execute(worker)
    .await?;
    sqlx::query(&format!(
        "UPDATE attachments a SET purge_after = NULL
         WHERE a.target_id IS NOT NULL AND NOT a.detached AND a.purge_after IS NOT NULL AND ({ALIVE})"
    ))
    .execute(worker)
    .await?;
    sqlx::query_scalar(
        "DELETE FROM attachments WHERE id IN (SELECT id FROM attachments WHERE purge_after < now() ORDER BY purge_after LIMIT $1 FOR UPDATE SKIP LOCKED)
         RETURNING id",
    )
    .bind(limit)
    .fetch_all(worker)
    .await
}

/// Tệp bị chặn còn nằm trên đĩa.
pub async fn blocked_on_disk(worker: &PgPool, limit: i64) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT id FROM attachments WHERE scan NOT IN ('pending','clean') AND NOT file_gone LIMIT $1",
    )
    .bind(limit)
    .fetch_all(worker)
    .await
}

pub async fn mark_gone(worker: &PgPool, id: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("UPDATE attachments SET file_gone = true WHERE id = $1")
        .bind(id)
        .execute(worker)
        .await?;
    Ok(())
}

/// Trong các id cho trước, id nào không có hàng (tệp mồ côi trên đĩa do tiến trình dừng giữa chừng).
pub async fn unknown(worker: &PgPool, ids: &[Uuid]) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT x FROM unnest($1::uuid[]) x WHERE NOT EXISTS (SELECT 1 FROM attachments a WHERE a.id = x)",
    )
    .bind(ids)
    .fetch_all(worker)
    .await
}
