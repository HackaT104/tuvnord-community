//! Xác thực S2S Community↔LMS: HMAC-SHA256 trên "ts\nnonce\nbody", chống replay bằng nonce + cửa sổ thời gian.
use std::{collections::HashMap, sync::Mutex};

use hmac::{Hmac, Mac};
use sha2::Sha256;
use subtle::ConstantTimeEq;

type HmacSha256 = Hmac<Sha256>;
pub const WINDOW_SECS: i64 = 60;

#[derive(Debug, PartialEq, Eq)]
pub enum AuthError {
    BadSignature,
    Expired,
    Replay,
}

fn mac(key: &[u8], ts: i64, nonce: &str, body: &[u8]) -> Vec<u8> {
    // new_from_slice chấp nhận mọi độ dài khóa; lỗi không xảy ra.
    let mut m = HmacSha256::new_from_slice(key).unwrap_or_else(|_| unreachable!());
    m.update(ts.to_string().as_bytes());
    m.update(b"\n");
    m.update(nonce.as_bytes());
    m.update(b"\n");
    m.update(body);
    m.finalize().into_bytes().to_vec()
}

pub fn sign(key: &[u8], ts: i64, nonce: &str, body: &[u8]) -> String {
    hex::encode(mac(key, ts, nonce, body))
}

/// Phần được ký của một lời gọi: tên thao tác rồi tới thân. Có tên thao tác để chữ ký của lời gọi này không dùng được cho lời
/// gọi khác. Không ký đường dẫn vì proxy có thể đổi tiền tố.
pub fn request_payload(action: &str, body: &[u8]) -> Vec<u8> {
    [action.as_bytes(), b"\n", body].concat()
}

/// Phía nhận (LMS thật hoặc mock). Giữ nonce đã thấy trong cửa sổ.
pub struct Verifier {
    key: Vec<u8>,
    seen: Mutex<HashMap<String, i64>>,
}

impl Verifier {
    pub fn new(key: &[u8]) -> Self {
        Self {
            key: key.to_vec(),
            seen: Mutex::new(HashMap::new()),
        }
    }

    pub fn verify(
        &self,
        ts: i64,
        nonce: &str,
        body: &[u8],
        sig_hex: &str,
        now: i64,
    ) -> Result<(), AuthError> {
        let Ok(sig) = hex::decode(sig_hex) else {
            return Err(AuthError::BadSignature);
        };
        let expected = mac(&self.key, ts, nonce, body);
        if !bool::from(expected.ct_eq(&sig)) {
            return Err(AuthError::BadSignature);
        }
        if (now - ts).abs() > WINDOW_SECS {
            return Err(AuthError::Expired);
        }
        let mut seen = self.seen.lock().map_err(|_| AuthError::BadSignature)?;
        seen.retain(|_, t| (now - *t).abs() <= WINDOW_SECS);
        if seen.insert(nonce.to_string(), ts).is_some() {
            return Err(AuthError::Replay);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn ok_then_replay() {
        let v = Verifier::new(b"k");
        let s = sign(b"k", 100, "n1", b"body");
        assert_eq!(v.verify(100, "n1", b"body", &s, 110), Ok(()));
        assert_eq!(
            v.verify(100, "n1", b"body", &s, 111),
            Err(AuthError::Replay)
        );
    }
    #[test]
    fn bad_signature_and_tamper() {
        let v = Verifier::new(b"k");
        let s = sign(b"k", 100, "n2", b"body");
        assert_eq!(
            v.verify(100, "n2", b"other", &s, 100),
            Err(AuthError::BadSignature)
        );
        assert_eq!(
            v.verify(100, "n2", b"body", "zz", 100),
            Err(AuthError::BadSignature)
        );
        let wrong = sign(b"x", 100, "n2", b"body");
        assert_eq!(
            v.verify(100, "n2", b"body", &wrong, 100),
            Err(AuthError::BadSignature)
        );
    }
    #[test]
    fn expired_and_future() {
        let v = Verifier::new(b"k");
        let s = sign(b"k", 100, "n3", b"b");
        assert_eq!(
            v.verify(100, "n3", b"b", &s, 100 + WINDOW_SECS + 1),
            Err(AuthError::Expired)
        );
        let s2 = sign(b"k", 1000, "n4", b"b");
        assert_eq!(
            v.verify(1000, "n4", b"b", &s2, 1000 - WINDOW_SECS - 1),
            Err(AuthError::Expired)
        );
    }
}
