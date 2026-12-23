//! Tiện ích dùng chung cho use case nội dung: nạp Actor, ánh xạ trạng thái, idempotency, modlog.
use domain::policy::{Action, Actor, ContentStatus, Target, can};
use sqlx::{Postgres, Transaction};
use store::actor::load_actor;
use uuid::Uuid;

use crate::qa::ServiceError;

pub const TITLE_MIN: usize = 6;
pub const TITLE_MAX: usize = 150;
pub const BODY_MAX: usize = 65_535;
pub const ANSWER_MIN: usize = 6;
pub const COMMENT_MIN: usize = 2;
pub const COMMENT_MAX: usize = 600;

pub fn status_of(s: &str) -> ContentStatus {
    match s {
        "open" | "visible" => ContentStatus::Open,
        "closed" | "archived" => ContentStatus::Closed,
        "pending" => ContentStatus::Pending,
        "hidden" => ContentStatus::Hidden,
        _ => ContentStatus::Deleted, // deleted | removed
    }
}

pub async fn actor_for(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    community: Uuid,
) -> Result<Actor, ServiceError> {
    load_actor(tx, user, community)
        .await?
        .ok_or(ServiceError::NotFound)
}

pub fn check_title(t: &str) -> Result<&str, ServiceError> {
    let t = t.trim();
    if !(TITLE_MIN..=TITLE_MAX).contains(&t.chars().count()) {
        return Err(ServiceError::Invalid("Tiêu đề phải từ 6 đến 150 ký tự"));
    }
    Ok(t)
}

pub fn check_body(b: &str, min: usize) -> Result<(), ServiceError> {
    let n = b.trim().chars().count();
    if n < min || b.chars().count() > BODY_MAX {
        return Err(ServiceError::Invalid(
            "Nội dung không hợp lệ (quá ngắn hoặc quá dài)",
        ));
    }
    Ok(())
}

/// Quyền sửa: tác giả (EditOwn) hoặc staff (EditAny). Trả `true` nếu là hành động của staff trên bài người khác (cần modlog).
pub fn authorize_edit(actor: &Actor, t: &Target) -> Result<bool, ServiceError> {
    if !can(actor, Action::Read, t) {
        return Err(ServiceError::NotFound);
    }
    if t.is_author && can(actor, Action::EditOwn, t) {
        return Ok(false);
    }
    if can(actor, Action::EditAny, t) {
        return Ok(!t.is_author);
    }
    Err(ServiceError::Forbidden)
}

/// Quyền xóa mềm: tác giả khi chưa có phản hồi, hoặc staff (kèm lý do, ghi modlog).
pub fn authorize_delete(
    actor: &Actor,
    t: &Target,
    has_replies: bool,
) -> Result<bool, ServiceError> {
    if !can(actor, Action::Read, t) {
        return Err(ServiceError::NotFound);
    }
    if t.is_author && !has_replies && can(actor, Action::EditOwn, t) {
        return Ok(false);
    }
    if can(actor, Action::Moderate, t) {
        return Ok(!t.is_author);
    }
    Err(ServiceError::Forbidden)
}

pub async fn modlog(
    tx: &mut Transaction<'_, Postgres>,
    community: Uuid,
    actor: Uuid,
    kind: &str,
    target_kind: &str,
    target_id: Uuid,
    reason: &str,
) -> Result<(), ServiceError> {
    sqlx::query("INSERT INTO modlog(community_id,actor_id,kind,target_kind,target_id,reason) VALUES ($1,$2,$3,$4,$5,$6)")
        .bind(community)
        .bind(actor)
        .bind(kind)
        .bind(target_kind)
        .bind(target_id.to_string())
        .bind(reason)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

pub fn require_reason(reason: Option<&str>) -> Result<&str, ServiceError> {
    match reason.map(str::trim) {
        Some(r) if r.chars().count() >= 3 => Ok(r),
        _ => Err(ServiceError::Invalid(
            "Cần nêu lý do khi xử lý nội dung của người khác",
        )),
    }
}

pub enum Begin {
    Proceed,
    Replay(serde_json::Value),
}

/// Idempotency-Key theo người dùng. `op` + tham số đi vào hash để cùng key dùng cho thao tác khác bị từ chối.
pub async fn idem_begin(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    key: &str,
    hash: &[u8],
) -> Result<Begin, ServiceError> {
    // INSERT chờ nếu request cùng key đang chạy (unique index) rồi mới thấy conflict ⇒ đọc kết quả đã commit.
    let inserted = sqlx::query("INSERT INTO idempotency_keys(user_id,key,request_hash) VALUES ($1,$2,$3) ON CONFLICT DO NOTHING")
        .bind(user)
        .bind(key)
        .bind(hash)
        .execute(&mut **tx)
        .await?
        .rows_affected();
    if inserted == 1 {
        return Ok(Begin::Proceed);
    }
    let (stored, body): (Vec<u8>, Option<serde_json::Value>) = sqlx::query_as(
        "SELECT request_hash, response_body FROM idempotency_keys WHERE user_id=$1 AND key=$2",
    )
    .bind(user)
    .bind(key)
    .fetch_one(&mut **tx)
    .await?;
    if stored != hash {
        return Err(ServiceError::IdempotencyMismatch);
    }
    body.map(Begin::Replay)
        .ok_or(ServiceError::IdempotencyInFlight)
}

pub async fn idem_finish(
    tx: &mut Transaction<'_, Postgres>,
    user: Uuid,
    key: &str,
    body: &serde_json::Value,
) -> Result<(), ServiceError> {
    sqlx::query("UPDATE idempotency_keys SET status_code = 201, response_body = $3 WHERE user_id=$1 AND key=$2")
        .bind(user)
        .bind(key)
        .bind(body)
        .execute(&mut **tx)
        .await?;
    Ok(())
}
