//! Hợp đồng với LMS (PROPOSED, docs/LMS_INTEGRATION.md). Trait để thay mock bằng client thật khi hợp đồng được xác nhận.
use std::{future::Future, pin::Pin};

use uuid::Uuid;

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
    /// Lỗi xác thực S2S (chữ ký/replay/hết hạn); chi tiết chỉ ở log.
    Auth,
    NotFound,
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
