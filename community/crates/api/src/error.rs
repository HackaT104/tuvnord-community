use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

#[derive(Debug, thiserror::Error)]
pub enum AppError {
    #[error("unauthenticated")]
    Unauthenticated,
    /// Gộp "không có quyền" và "không tồn tại" (không lộ sự tồn tại của tài nguyên).
    #[error("not found")]
    NotFound,
    #[error("forbidden origin")]
    BadOrigin,
    #[error("bad request: {0}")]
    BadRequest(&'static str),
    #[error("forbidden")]
    Forbidden,
    #[error("rate limited")]
    RateLimited { retry_after_secs: u32 },
    #[error("conflict")]
    Conflict(&'static str),
    #[error("payload too large")]
    TooLarge,
    #[error("unprocessable")]
    Unprocessable(&'static str),
    #[error("upstream unavailable")]
    Unavailable,
    #[error("internal error")]
    Internal,
}

/// Quá tải (hết kết nối trong hạn, hoặc truy vấn vượt `statement_timeout` – SQLSTATE 57014) ⇒ 503 để client thử lại,
/// thay vì 500 hoặc treo tới hết timeout 30 s của request.
fn is_overload(e: &sqlx::Error) -> bool {
    matches!(e, sqlx::Error::PoolTimedOut)
        || e.as_database_error()
            .and_then(|d| d.code())
            .is_some_and(|c| c == "57014")
}

impl From<sqlx::Error> for AppError {
    fn from(e: sqlx::Error) -> Self {
        if is_overload(&e) {
            tracing::warn!(error = %e, "database overloaded");
            return AppError::Unavailable;
        }
        tracing::error!(error = %e, "database error");
        AppError::Internal
    }
}
impl From<store::StoreError> for AppError {
    fn from(e: store::StoreError) -> Self {
        match e {
            store::StoreError::Db(err) => err.into(),
            other => {
                tracing::error!(error = %other, "store error");
                AppError::Internal
            }
        }
    }
}

impl AppError {
    /// (HTTP status, mã ổn định cho client, thông báo) — dùng chung cho HTTP và WebSocket.
    pub fn parts(&self) -> (StatusCode, &'static str, &'static str) {
        match self {
            AppError::Unauthenticated => {
                (StatusCode::UNAUTHORIZED, "unauthenticated", "Cần đăng nhập")
            }
            AppError::NotFound => (StatusCode::NOT_FOUND, "not_found", "Không tìm thấy"),
            AppError::BadOrigin => (StatusCode::FORBIDDEN, "bad_origin", "Yêu cầu bị từ chối"),
            AppError::Forbidden => (
                StatusCode::FORBIDDEN,
                "forbidden",
                "Bạn không có quyền thực hiện thao tác này",
            ),
            AppError::RateLimited { .. } => (
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "Bạn thao tác quá nhanh, vui lòng thử lại sau",
            ),
            AppError::Conflict(m) => (StatusCode::CONFLICT, "conflict", *m),
            AppError::Unprocessable(m) => (StatusCode::UNPROCESSABLE_ENTITY, "unprocessable", *m),
            AppError::TooLarge => (
                StatusCode::PAYLOAD_TOO_LARGE,
                "too_large",
                "Tệp lớn hơn 5 MB",
            ),
            AppError::BadRequest(m) => (StatusCode::BAD_REQUEST, "bad_request", *m),
            AppError::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "Dịch vụ tạm thời không khả dụng",
            ),
            AppError::Internal => (
                StatusCode::INTERNAL_SERVER_ERROR,
                "internal",
                "Lỗi hệ thống",
            ),
        }
    }
}

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let (status, code, msg) = self.parts();
        // request_id được middleware chèn vào header phản hồi; không lộ chi tiết nội bộ.
        let mut resp = (status, Json(json!({ "code": code, "message": msg }))).into_response();
        if let AppError::RateLimited { retry_after_secs } = self
            && let Ok(v) = axum::http::HeaderValue::from_str(&retry_after_secs.to_string())
        {
            resp.headers_mut()
                .insert(axum::http::header::RETRY_AFTER, v);
        }
        resp
    }
}

impl From<services::qa::ServiceError> for AppError {
    fn from(e: services::qa::ServiceError) -> Self {
        use services::qa::ServiceError as S;
        match e {
            S::NotFound => AppError::NotFound,
            S::Forbidden => AppError::Forbidden,
            S::Invalid(m) => AppError::Unprocessable(m),
            S::Conflict(m) => AppError::Conflict(m),
            S::IdempotencyMismatch => {
                AppError::Unprocessable("Idempotency-Key đã dùng cho yêu cầu khác")
            }
            S::IdempotencyInFlight => {
                AppError::Conflict("Yêu cầu cùng Idempotency-Key đang được xử lý")
            }
            S::Db(err) => err.into(),
            S::Store(err) => err.into(),
        }
    }
}

/// Envelope lỗi chuẩn (chỉ dùng để mô tả OpenAPI; phản hồi thực do `AppError` sinh).
#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct ApiError {
    pub code: String,
    pub message: String,
}
