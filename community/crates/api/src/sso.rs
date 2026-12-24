//! SSO SP-initiated: /auth/login → LMS authorize → /auth/callback (state + PKCE + exchange S2S).
use std::net::SocketAddr;

use axum::{
    extract::{ConnectInfo, Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Redirect, Response},
};
use serde::Deserialize;
use subtle::ConstantTimeEq;

use crate::{
    AppState,
    error::AppError,
    lms::{LmsError, code_hash, pkce_challenge},
    ratelimit,
    session::{self, cookie_value, random_token, set_cookie},
};

pub const STATE_COOKIE: &str = "__Host-sso_state";

pub async fn login(
    State(s): State<AppState>,
    parts: axum::http::request::Parts,
) -> Result<Response, AppError> {
    let peer = parts
        .extensions
        .get::<ConnectInfo<SocketAddr>>()
        .map(|c| c.0);
    let headers = &parts.headers;
    ratelimit::check(
        &s,
        &format!("login:ip:{}", ratelimit::client_ip(&s, headers, peer)),
        s.limits.login_ip,
    )
    .await?;
    let state = random_token();
    let verifier = random_token();
    let url = format!(
        "{}?state={}&challenge={}",
        s.lms_authorize_url,
        state,
        pkce_challenge(&verifier)
    );
    let mut resp = Redirect::to(&url).into_response();
    // Ràng buộc state + verifier với trình duyệt đã bắt đầu luồng (chống login CSRF).
    resp.headers_mut().append(
        header::SET_COOKIE,
        set_cookie(
            STATE_COOKIE,
            &format!("{state}.{verifier}"),
            300,
            s.secure_cookies,
        ),
    );
    Ok(resp)
}

/// Nút "Learning Portal": tới trang chủ của LMS, suy ra từ địa chỉ đăng nhập nên không cần thêm cấu hình.
pub async fn lms_home(State(s): State<AppState>) -> Result<Redirect, AppError> {
    let u: axum::http::Uri = s
        .lms_authorize_url
        .parse()
        .map_err(|_| AppError::NotFound)?;
    match (u.scheme_str(), u.authority()) {
        (Some(scheme @ ("https" | "http")), Some(host)) => {
            Ok(Redirect::to(&format!("{scheme}://{host}/")))
        }
        _ => Err(AppError::NotFound),
    }
}

#[derive(Deserialize)]
pub struct Callback {
    code: String,
    state: String,
}

pub async fn callback(
    State(s): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<Callback>,
) -> Result<Response, AppError> {
    let cookie = cookie_value(&headers, STATE_COOKIE)
        .ok_or(AppError::BadRequest("Phiên đăng nhập không hợp lệ"))?;
    let (state, verifier) = cookie
        .split_once('.')
        .ok_or(AppError::BadRequest("Phiên đăng nhập không hợp lệ"))?;
    if !bool::from(state.as_bytes().ct_eq(q.state.as_bytes())) {
        return Err(AppError::BadRequest("Phiên đăng nhập không hợp lệ"));
    }
    let identity = s
        .lms
        .exchange(&q.code, verifier)
        .await
        .map_err(|e| match e {
            LmsError::Unavailable => AppError::Unavailable,
            // Không phân biệt lý do cho client; chi tiết chỉ ở log.
            other => {
                tracing::warn!(?other, "sso exchange rejected");
                AppError::BadRequest("Phiên đăng nhập không hợp lệ")
            }
        })?;
    // Đốt mã SAU khi LMS xác nhận: chỉ mã thật mới được lưu. Hai yêu cầu cùng lúc thì chỉ một cái chèn được.
    let first =
        sqlx::query("INSERT INTO sso_used_codes(code_hash) VALUES ($1) ON CONFLICT DO NOTHING")
            .bind(code_hash(&q.code))
            .execute(s.db.pool())
            .await?
            .rows_affected()
            == 1;
    if !first {
        tracing::warn!("mã đăng nhập bị dùng lại");
        return Err(AppError::BadRequest("Phiên đăng nhập không hợp lệ"));
    }
    if !identity.is_active {
        return Err(AppError::Unauthenticated);
    }
    let uid = services::community::sync_user(&s.db, &identity)
        .await?
        .user_id;
    let token = session::create(&s, uid).await?;
    let mut resp = (StatusCode::FOUND, [(header::LOCATION, "/")]).into_response();
    resp.headers_mut().append(
        header::SET_COOKIE,
        set_cookie(
            session::COOKIE,
            &token,
            i64::from(session::ABSOLUTE_TTL_HOURS) * 3600,
            s.secure_cookies,
        ),
    );
    resp.headers_mut().append(
        header::SET_COOKIE,
        set_cookie(STATE_COOKIE, "", 0, s.secure_cookies),
    );
    Ok(resp)
}
