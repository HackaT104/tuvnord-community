use axum::{
    Json,
    extract::State,
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use rand::RngCore;
use serde_json::json;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::{AppState, error::AppError};

pub const COOKIE: &str = "__Host-community_session";
pub const ABSOLUTE_TTL_HOURS: i32 = 8;
pub const IDLE_TTL_MINUTES: i32 = 60;

pub fn random_token() -> String {
    let mut b = [0u8; 32];
    rand::rng().fill_bytes(&mut b);
    URL_SAFE_NO_PAD.encode(b)
}

pub fn hash_token(t: &str) -> Vec<u8> {
    Sha256::digest(t.as_bytes()).to_vec()
}

pub fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';')
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, _)| *k == name)
        .map(|(_, v)| v.to_string())
}

pub fn set_cookie(name: &str, value: &str, max_age: i64, secure: bool) -> HeaderValue {
    let sec = if secure { "; Secure" } else { "" };
    HeaderValue::from_str(&format!(
        "{name}={value}; Path=/; HttpOnly; SameSite=Lax; Max-Age={max_age}{sec}"
    ))
    .unwrap_or_else(|_| HeaderValue::from_static(""))
}

pub async fn create(state: &AppState, user_id: Uuid) -> Result<String, AppError> {
    let token = random_token();
    sqlx::query(
        "INSERT INTO sessions(id_hash,user_id,expires_at) VALUES ($1,$2, now() + make_interval(hours => $3))",
    )
    .bind(hash_token(&token))
    .bind(user_id)
    .bind(ABSOLUTE_TTL_HOURS)
    .execute(state.db.pool())
    .await?;
    Ok(token)
}

#[derive(Debug, Clone)]
pub struct Principal {
    pub user_id: Uuid,
    pub display_name: String,
    pub role: String,
}

/// Phiên hợp lệ: chưa thu hồi, chưa hết hạn tuyệt đối, không idle quá hạn, user còn active.
pub async fn authenticate(state: &AppState, headers: &HeaderMap) -> Result<Principal, AppError> {
    let hash = cookie_hash(headers).ok_or(AppError::Unauthenticated)?;
    authenticate_hash(state, &hash).await
}

pub fn cookie_hash(headers: &HeaderMap) -> Option<Vec<u8>> {
    cookie_value(headers, COOKIE).map(|t| hash_token(&t))
}

/// Các phiên còn hiệu lực trong danh sách. Chỉ đọc: không gia hạn idle.
pub async fn valid_hashes(
    state: &AppState,
    hashes: &[Vec<u8>],
) -> Result<std::collections::HashSet<Vec<u8>>, AppError> {
    let v: Vec<Vec<u8>> = sqlx::query_scalar(
        "SELECT s.id_hash FROM sessions s JOIN users u ON u.id = s.user_id
         WHERE s.id_hash = ANY($1) AND s.revoked_at IS NULL AND s.expires_at > now()
           AND s.last_seen_at > now() - make_interval(mins => $2) AND u.status = 'active'",
    )
    .bind(hashes)
    .bind(IDLE_TTL_MINUTES)
    .fetch_all(state.db.pool())
    .await?;
    Ok(v.into_iter().collect())
}
pub async fn is_valid(state: &AppState, hash: &[u8]) -> Result<bool, AppError> {
    Ok(!valid_hashes(state, &[hash.to_vec()]).await?.is_empty())
}

/// Như `authenticate` nhưng nhận SHA-256 của token (WebSocket không giữ token thô).
pub async fn authenticate_hash(state: &AppState, hash: &[u8]) -> Result<Principal, AppError> {
    let row: Option<(Uuid, String, String)> = sqlx::query_as(
        // Mốc "còn hoạt động" chỉ ghi tối đa mỗi phút một lần: ghi ở mọi request là một lần commit xuống đĩa cho cả request chỉ đọc.
        "WITH ok AS (
           SELECT s.id_hash, u.id, u.display_name, u.role_cache FROM sessions s JOIN users u ON u.id = s.user_id
           WHERE s.id_hash = $1 AND s.revoked_at IS NULL AND s.expires_at > now()
             AND s.last_seen_at > now() - make_interval(mins => $2) AND u.status = 'active'
         ), touch AS (
           UPDATE sessions SET last_seen_at = now()
           WHERE id_hash IN (SELECT id_hash FROM ok) AND last_seen_at < now() - interval '1 minute'
         )
         SELECT id, display_name, role_cache FROM ok",
    )
    .bind(hash)
    .bind(IDLE_TTL_MINUTES)
    .fetch_optional(state.db.pool())
    .await?;
    row.map(|(user_id, display_name, role)| Principal {
        user_id,
        display_name,
        role,
    })
    .ok_or(AppError::Unauthenticated)
}

#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct MeResponse {
    pub id: Uuid,
    pub display_name: String,
    pub role: String,
}

#[utoipa::path(get, path = "/api/me", operation_id = "get_me", tag = "identity",
    responses((status = 200, body = MeResponse), (status = 401, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn me(
    State(s): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<serde_json::Value>, AppError> {
    let p = authenticate(&s, &headers).await?;
    Ok(Json(
        json!({ "id": p.user_id, "display_name": p.display_name, "role": p.role }),
    ))
}

#[utoipa::path(post, path = "/api/logout", operation_id = "logout", tag = "identity",
    responses((status = 200, description = "Đã thu hồi phiên"), (status = 403, body = crate::error::ApiError, description = "Origin không hợp lệ")))]
pub async fn logout(State(s): State<AppState>, headers: HeaderMap) -> Result<Response, AppError> {
    if let Some(t) = cookie_value(&headers, COOKIE) {
        sqlx::query("UPDATE sessions SET revoked_at = now() WHERE id_hash = $1")
            .bind(hash_token(&t))
            .execute(s.db.pool())
            .await?;
        s.hub.close_sessions(&[hash_token(&t)]);
    }
    let mut resp = Json(json!({ "ok": true })).into_response();
    resp.headers_mut().append(
        header::SET_COOKIE,
        set_cookie(COOKIE, "", 0, s.secure_cookies),
    );
    Ok(resp)
}
