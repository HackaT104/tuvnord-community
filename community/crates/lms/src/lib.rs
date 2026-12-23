//! Hợp đồng Community ↔ LMS (PROPOSED, docs/LMS_INTEGRATION.md): kiểu dữ liệu và bản đọc database LMS.
pub mod db;

use std::{
    future::Future,
    pin::Pin,
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// LMS chỉ lưu giá trị này, không lưu mã.
pub fn code_hash(code: &str) -> Vec<u8> {
    Sha256::digest(code.as_bytes()).to_vec()
}

pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enrollment {
    /// Mã khóa học bên LMS (tham chiếu mềm).
    pub course_id: String,
    pub course_name: String,
    /// "learner" | "instructor" (vai trò TRONG khóa học).
    pub role: String,
    /// false = hết hạn/hủy ghi danh ⇒ chuyển sang chỉ đọc (D3).
    pub active: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Organization {
    pub org_id: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LmsIdentity {
    pub lms_user_id: Uuid,
    pub display_name: String,
    /// super_admin | lms_admin | instructor | learner | org_manager
    pub role: String,
    pub is_active: bool,
    pub organization: Option<Organization>,
    pub enrollments: Vec<Enrollment>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum LmsError {
    InvalidCode,
    /// LMS trả lời RÕ RÀNG là không có người này ⇒ tài khoản sẽ bị khóa. Nghi ngờ thì dùng `Unavailable`.
    NotFound,
    /// Mọi thứ khác: không kết nối được, hết giờ, mất quyền, dữ liệu LMS rỗng.
    Unavailable,
    /// Dữ liệu của riêng một người bị sai (vai trò lạ, trùng dòng). Không nói gì về tình trạng của LMS.
    BadData,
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
