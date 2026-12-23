//! Client S2S tới LMS + bản mock (dữ liệu giả). Hợp đồng là PROPOSED (docs/LMS_INTEGRATION.md).
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::hmac_auth::{self, Verifier};

pub use services::lms::{BoxFut, Enrollment, LmsClient, LmsError, LmsIdentity, Organization};

pub fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn pkce_challenge(verifier: &str) -> String {
    URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()))
}

struct Issued {
    identity: LmsIdentity,
    challenge: String,
    issued_at: i64,
}

/// Mock LMS: tự phát code (dùng 1 lần, TTL 60 s), kiểm HMAC/nonce thật như LMS sẽ làm.
pub struct MockLms {
    key: Vec<u8>,
    verifier: Verifier,
    codes: Mutex<HashMap<String, Issued>>,
    /// Trạng thái "hiện tại" của người dùng ở LMS (dùng cho introspect).
    profiles: Mutex<HashMap<Uuid, LmsIdentity>>,
    pub clock_offset: Mutex<i64>,
}

impl MockLms {
    pub fn new(key: &[u8]) -> Self {
        Self {
            key: key.to_vec(),
            verifier: Verifier::new(key),
            codes: Mutex::new(HashMap::new()),
            profiles: Mutex::new(HashMap::new()),
            clock_offset: Mutex::new(0),
        }
    }

    /// Mô phỏng LMS sau khi người dùng đăng nhập và xác nhận authorize.
    pub fn issue_code(&self, identity: LmsIdentity, challenge: &str) -> String {
        self.set_profile(identity.clone());
        let code = Uuid::now_v7().simple().to_string();
        if let Ok(mut c) = self.codes.lock() {
            c.insert(
                code.clone(),
                Issued {
                    identity,
                    challenge: challenge.to_string(),
                    issued_at: now_secs(),
                },
            );
        }
        code
    }

    fn handle(&self, code: &str, verifier: &str) -> Result<LmsIdentity, LmsError> {
        // Client ký thân yêu cầu; mock (đóng vai LMS) xác minh.
        let body = format!("{code}|{verifier}");
        let ts = now_secs() + self.clock_offset.lock().map(|g| *g).unwrap_or(0);
        let nonce = Uuid::now_v7().to_string();
        let sig = hmac_auth::sign(&self.key, ts, &nonce, body.as_bytes());
        self.verifier
            .verify(ts, &nonce, body.as_bytes(), &sig, now_secs())
            .map_err(|_| LmsError::Auth)?;
        let mut codes = self.codes.lock().map_err(|_| LmsError::Unavailable)?;
        let issued = codes.remove(code).ok_or(LmsError::InvalidCode)?; // dùng 1 lần
        if now_secs() - issued.issued_at > 60 || pkce_challenge(verifier) != issued.challenge {
            return Err(LmsError::InvalidCode);
        }
        Ok(issued.identity)
    }

    /// Đặt/ghi đè trạng thái người dùng ở LMS (mô phỏng admin đổi ghi danh, khóa tài khoản...).
    pub fn set_profile(&self, identity: LmsIdentity) {
        if let Ok(mut p) = self.profiles.lock() {
            p.insert(identity.lms_user_id, identity);
        }
    }

    fn handle_introspect(&self, id: Uuid) -> Result<LmsIdentity, LmsError> {
        let body = id.to_string();
        let ts = now_secs() + self.clock_offset.lock().map(|g| *g).unwrap_or(0);
        let nonce = Uuid::now_v7().to_string();
        let sig = hmac_auth::sign(&self.key, ts, &nonce, body.as_bytes());
        self.verifier
            .verify(ts, &nonce, body.as_bytes(), &sig, now_secs())
            .map_err(|_| LmsError::Auth)?;
        self.profiles
            .lock()
            .map_err(|_| LmsError::Unavailable)?
            .get(&id)
            .cloned()
            .ok_or(LmsError::NotFound)
    }

    /// Test: làm code hết hạn.
    pub fn age_codes(&self, secs: i64) {
        if let Ok(mut c) = self.codes.lock() {
            for i in c.values_mut() {
                i.issued_at -= secs;
            }
        }
    }
}

impl LmsClient for MockLms {
    fn exchange<'a>(
        &'a self,
        code: &'a str,
        verifier: &'a str,
    ) -> BoxFut<'a, Result<LmsIdentity, LmsError>> {
        Box::pin(async move { self.handle(code, verifier) })
    }

    fn introspect<'a>(&'a self, lms_user_id: Uuid) -> BoxFut<'a, Result<LmsIdentity, LmsError>> {
        Box::pin(async move { self.handle_introspect(lms_user_id) })
    }
}
