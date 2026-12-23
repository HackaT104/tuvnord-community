//! LMS trong bộ nhớ, chỉ dùng cho test. Bản đọc database thật được thử ở crates/fake-lms.
use std::{
    collections::HashMap,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

use community_api::lms::{BoxFut, LmsClient, LmsError, LmsIdentity, now_secs, pkce_challenge};
use uuid::Uuid;

struct Issued {
    identity: LmsIdentity,
    challenge: String,
    issued_at: i64,
}

/// Như LMS thật: mã sống 60 giây và KHÔNG bị xóa khi dùng (Community chỉ đọc); dùng một lần là việc của callback.
#[derive(Default)]
pub struct MockLms {
    codes: Mutex<HashMap<String, Issued>>,
    /// Trạng thái "hiện tại" của người dùng ở LMS (dùng cho introspect).
    profiles: Mutex<HashMap<Uuid, LmsIdentity>>,
    pub down: AtomicBool,
}

impl MockLms {
    /// Mô phỏng LMS sau khi người dùng đăng nhập và xác nhận authorize.
    pub fn issue_code(&self, identity: LmsIdentity, challenge: &str) -> String {
        self.set_profile(identity.clone());
        let code = Uuid::now_v7().simple().to_string();
        self.codes.lock().unwrap().insert(
            code.clone(),
            Issued {
                identity,
                challenge: challenge.to_string(),
                issued_at: now_secs(),
            },
        );
        code
    }

    /// Đặt/ghi đè trạng thái người dùng ở LMS (mô phỏng admin đổi ghi danh, khóa tài khoản...).
    pub fn set_profile(&self, identity: LmsIdentity) {
        self.profiles
            .lock()
            .unwrap()
            .insert(identity.lms_user_id, identity);
    }

    /// Test: làm code hết hạn.
    pub fn age_codes(&self, secs: i64) {
        for i in self.codes.lock().unwrap().values_mut() {
            i.issued_at -= secs;
        }
    }

    fn up(&self) -> Result<(), LmsError> {
        if self.down.load(Ordering::SeqCst) {
            return Err(LmsError::Unavailable);
        }
        Ok(())
    }
}

impl LmsClient for MockLms {
    fn exchange<'a>(
        &'a self,
        code: &'a str,
        verifier: &'a str,
    ) -> BoxFut<'a, Result<LmsIdentity, LmsError>> {
        Box::pin(async move {
            self.up()?;
            let codes = self.codes.lock().unwrap();
            let i = codes.get(code).ok_or(LmsError::InvalidCode)?;
            if now_secs() - i.issued_at > 60 || pkce_challenge(verifier) != i.challenge {
                return Err(LmsError::InvalidCode);
            }
            Ok(i.identity.clone())
        })
    }

    fn introspect<'a>(&'a self, lms_user_id: Uuid) -> BoxFut<'a, Result<LmsIdentity, LmsError>> {
        Box::pin(async move {
            self.up()?;
            self.profiles
                .lock()
                .unwrap()
                .get(&lms_user_id)
                .cloned()
                .ok_or(LmsError::NotFound)
        })
    }
}
