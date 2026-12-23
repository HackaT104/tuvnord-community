//! Hợp đồng Community ↔ LMS (PROPOSED, docs/LMS_INTEGRATION.md): kiểu dữ liệu, chữ ký và client HTTP.
pub mod client;
pub mod hmac_auth;

use std::{
    future::Future,
    pin::Pin,
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub const HEADER_KEY_ID: &str = "x-community-key-id";
pub const HEADER_TIMESTAMP: &str = "x-community-timestamp";
pub const HEADER_NONCE: &str = "x-community-nonce";
pub const HEADER_SIGNATURE: &str = "x-community-signature";

/// Mã lỗi trong thân `{"error": "..."}`. Chỉ các mã này mới có nghĩa; mã HTTP một mình thì không.
pub const ERR_INVALID_CODE: &str = "invalid_code";
pub const ERR_USER_NOT_FOUND: &str = "user_not_found";
pub const ERR_UNAUTHORIZED: &str = "unauthorized";

#[derive(Debug, Serialize, Deserialize)]
pub struct ExchangeRequest {
    pub code: String,
    pub verifier: String,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct IntrospectRequest {
    pub lms_user_id: Uuid,
}
#[derive(Debug, Serialize, Deserialize)]
pub struct ErrorBody {
    pub error: String,
}

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Enrollment {
    /// Mã khóa học bên LMS (tham chiếu mềm).
    pub course_id: String,
    pub course_name: String,
    /// "learner" | "instructor" (vai trò TRONG khóa học).
    pub role: String,
    /// false = hết hạn/hủy ghi danh ⇒ chuyển sang chỉ đọc (D3).
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Organization {
    pub org_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LmsIdentity {
    pub lms_user_id: Uuid,
    pub display_name: String,
    /// super_admin | lms_admin | instructor | learner | org_manager
    pub role: String,
    pub is_active: bool,
    /// Bắt buộc có mặt (được phép null). Thiếu trường là lỗi, không phải "không thuộc đơn vị nào": coi thiếu là rỗng thì một
    /// lỗi ở LMS sẽ lặng lẽ tước quyền của mọi người.
    #[serde(deserialize_with = "Option::deserialize")]
    pub organization: Option<Organization>,
    pub enrollments: Vec<Enrollment>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LmsError {
    InvalidCode,
    /// Lỗi xác thực S2S (chữ ký/replay/hết hạn); chi tiết chỉ ở log.
    Auth,
    /// LMS trả lời RÕ RÀNG là không có người này ⇒ tài khoản sẽ bị khóa. Không dùng cho 404 chung chung.
    NotFound,
    /// Mọi thứ khác: không kết nối được, hết giờ, 5xx, câu trả lời sai định dạng.
    Unavailable,
}

pub type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait LmsClient: Send + Sync {
    /// Đổi code SSO (một lần) lấy danh tính + ghi danh.
    fn exchange<'a>(
        &'a self,
        code: &'a str,
        verifier: &'a str,
    ) -> BoxFut<'a, Result<LmsIdentity, LmsError>>;
    /// Đồng bộ định kỳ: trạng thái hiện tại của một người dùng.
    fn introspect<'a>(&'a self, lms_user_id: Uuid) -> BoxFut<'a, Result<LmsIdentity, LmsError>>;
}
