use axum::{
    extract::{Request, State},
    http::{HeaderValue, Method},
    middleware::Next,
    response::{IntoResponse, Response},
};

use crate::{AppState, error::AppError};

pub async fn request_id(mut req: Request, next: Next) -> Response {
    let id = uuid::Uuid::now_v7().to_string();
    if let Ok(v) = HeaderValue::from_str(&id) {
        req.headers_mut().insert("x-request-id", v.clone());
        let mut resp = next.run(req).await;
        resp.headers_mut().insert("x-request-id", v);
        return resp;
    }
    next.run(req).await
}

/// CSRF lớp bổ sung: phương thức thay đổi trạng thái phải mang Origin khớp.
pub async fn origin_check(State(s): State<AppState>, req: Request, next: Next) -> Response {
    let safe = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if !safe {
        let ok = req
            .headers()
            .get("origin")
            .and_then(|v| v.to_str().ok())
            .is_some_and(|o| o == s.allowed_origin);
        if !ok {
            return AppError::BadOrigin.into_response();
        }
    }
    next.run(req).await
}

/// Từ chối sớm (401) mọi `/api/*` không mang cookie phiên, TRƯỚC khi các extractor body/query chạy — người chưa đăng nhập
/// không nhận được thông báo lỗi schema (tên trường, kiểu) của endpoint. Chỉ kiểm sự hiện diện; hiệu lực phiên vẫn do handler kiểm.
pub async fn require_session_cookie(req: Request, next: Next) -> Response {
    let p = req.uri().path();
    let public = !p.starts_with("/api/") || p == "/api/logout";
    if !public && crate::session::cookie_value(req.headers(), crate::session::COOKIE).is_none() {
        return AppError::Unauthenticated.into_response();
    }
    next.run(req).await
}

/// Header an toàn cho mọi phản hồi của API. `no-store`: JSON là dữ liệu riêng của từng người dùng, không được cache chung
/// (Caddy/CDN/trình duyệt dùng chung); `nosniff`: không cho trình duyệt đoán MIME. CSP/HSTS của trang web do Caddy đặt (ARCHITECTURE §8).
pub async fn security_headers(req: Request, next: Next) -> Response {
    let sensitive = req.uri().path().starts_with("/api/") || req.uri().path().starts_with("/auth/");
    let mut resp = next.run(req).await;
    let h = resp.headers_mut();
    h.insert(
        "x-content-type-options",
        HeaderValue::from_static("nosniff"),
    );
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    // Tệp đính kèm tự đặt `private, no-cache` (trình duyệt giữ bản sao nhưng phải hỏi lại quyền mỗi lần dùng).
    if sensitive && !h.contains_key("cache-control") {
        h.insert("cache-control", HeaderValue::from_static("no-store"));
    }
    resp
}

/// Giới hạn tần suất cho MỌI thao tác ghi của một người dùng (cộng dồn endpoint) — chặn spam sửa/xóa/watch/bookmark/resolve
/// vốn không có bucket riêng. Chỉ tính cho phiên hợp lệ (phiên sai đi tiếp để handler trả 401; không tạo bucket cho cookie rác).
/// Chạy SAU origin_check/require_session_cookie. `/api/logout` được miễn.
pub async fn write_limit(State(s): State<AppState>, req: Request, next: Next) -> Response {
    let safe = matches!(*req.method(), Method::GET | Method::HEAD | Method::OPTIONS);
    if !safe && req.uri().path().starts_with("/api/") && req.uri().path() != "/api/logout" {
        match crate::session::authenticate(&s, req.headers()).await {
            Ok(p) => {
                if let Err(e) = crate::ratelimit::check(
                    &s,
                    &format!("write:user:{}", p.user_id),
                    s.limits.write,
                )
                .await
                {
                    return e.into_response();
                }
            }
            Err(AppError::Unauthenticated) => {}
            Err(e) => return e.into_response(),
        }
    }
    next.run(req).await
}
