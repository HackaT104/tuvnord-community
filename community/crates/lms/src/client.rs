//! Client HTTP tới LMS.
//!
//! Nguyên tắc: nghi ngờ thì trả `Unavailable`. `NotFound` làm tài khoản bị khóa, nên chỉ trả khi LMS nói đúng mã
//! `user_not_found`; một 404 chung chung (sai đường dẫn, proxy cấu hình lại) là LMS lỗi.
use std::time::Duration;

use reqwest::{Client, StatusCode, Url, redirect::Policy};
use serde::Serialize;
use uuid::Uuid;

use crate::{
    BoxFut, ERR_INVALID_CODE, ERR_UNAUTHORIZED, ERR_USER_NOT_FOUND, ErrorBody, ExchangeRequest,
    HEADER_KEY_ID, HEADER_NONCE, HEADER_SIGNATURE, HEADER_TIMESTAMP, IntrospectRequest, LmsClient,
    LmsError, LmsIdentity, hmac_auth, now_secs,
};

const MAX_BODY: usize = 512 * 1024;
const MIN_KEY: usize = 32;
const ROLES: [&str; 5] = [
    "super_admin",
    "lms_admin",
    "instructor",
    "learner",
    "org_manager",
];

pub struct HttpLms {
    http: Client,
    base: String,
    key: Vec<u8>,
    key_id: String,
}

impl HttpLms {
    /// `base`: địa chỉ API, vd `https://lms.example/api/community`; các thao tác là `<base>/exchange` và `<base>/introspect`.
    pub fn new(base: &str, key: &str, key_id: &str) -> Result<Self, String> {
        Self::with_timeout(base, key, key_id, Duration::from_secs(5))
    }

    pub fn with_timeout(
        base: &str,
        key: &str,
        key_id: &str,
        timeout: Duration,
    ) -> Result<Self, String> {
        let url = Url::parse(base).map_err(|e| format!("LMS_API_URL không hợp lệ: {e}"))?;
        let local = matches!(url.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"));
        if url.scheme() != "https" && !(url.scheme() == "http" && local) {
            return Err(
                "LMS_API_URL phải là https (http chỉ được dùng với địa chỉ nội bộ máy)".into(),
            );
        }
        if url.query().is_some() || url.fragment().is_some() {
            return Err("LMS_API_URL không được có ? hoặc #".into());
        }
        if key.len() < MIN_KEY {
            return Err(format!("LMS_HMAC_KEY phải có ít nhất {MIN_KEY} ký tự"));
        }
        if key_id.is_empty()
            || !key_id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        {
            return Err("LMS_HMAC_KEY_ID chỉ gồm chữ, số và dấu gạch ngang".into());
        }
        let http = Client::builder()
            .connect_timeout(timeout.min(Duration::from_secs(3)))
            .timeout(timeout)
            // Không theo chuyển hướng (chữ ký và code chỉ dành cho LMS), không đi qua proxy hệ thống.
            .redirect(Policy::none())
            .no_proxy()
            .user_agent("tuvnord-community")
            .build()
            .map_err(|e| format!("không tạo được HTTP client: {e}"))?;
        Ok(Self {
            http,
            base: base.trim_end_matches('/').to_string(),
            key: key.as_bytes().to_vec(),
            key_id: key_id.to_string(),
        })
    }

    async fn call(&self, action: &str, req: &impl Serialize) -> Result<LmsIdentity, LmsError> {
        let body = serde_json::to_vec(req).map_err(|_| LmsError::Unavailable)?;
        let ts = now_secs();
        let nonce = Uuid::now_v7().to_string();
        let sig = hmac_auth::sign(
            &self.key,
            ts,
            &nonce,
            &hmac_auth::request_payload(action, &body),
        );
        let fail = |why: &str| {
            tracing::warn!(action, why, "LMS không trả lời đúng");
            LmsError::Unavailable
        };
        let mut resp = self
            .http
            .post(format!("{}/{action}", self.base))
            .header("content-type", "application/json")
            .header(HEADER_KEY_ID, &self.key_id)
            .header(HEADER_TIMESTAMP, ts)
            .header(HEADER_NONCE, nonce)
            .header(HEADER_SIGNATURE, sig)
            .body(body)
            .send()
            .await
            .map_err(|e| fail(&e.to_string()))?;
        let status = resp.status();
        let mut data = Vec::new();
        while let Some(c) = resp.chunk().await.map_err(|e| fail(&e.to_string()))? {
            if data.len() + c.len() > MAX_BODY {
                return Err(fail("câu trả lời quá dài"));
            }
            data.extend_from_slice(&c);
        }
        if status == StatusCode::OK {
            let id: LmsIdentity =
                serde_json::from_slice(&data).map_err(|e| fail(&format!("sai định dạng: {e}")))?;
            return check(&id).map(|()| id.clone()).map_err(fail);
        }
        let code = serde_json::from_slice::<ErrorBody>(&data)
            .map(|e| e.error)
            .unwrap_or_default();
        match (status, code.as_str()) {
            (StatusCode::NOT_FOUND, ERR_USER_NOT_FOUND) if action == "introspect" => {
                Err(LmsError::NotFound)
            }
            (StatusCode::BAD_REQUEST, ERR_INVALID_CODE) if action == "exchange" => {
                Err(LmsError::InvalidCode)
            }
            (StatusCode::UNAUTHORIZED, ERR_UNAUTHORIZED) => {
                tracing::error!(action, key_id = %self.key_id, "LMS từ chối chữ ký; kiểm tra khóa HMAC và đồng hồ hai máy");
                Err(LmsError::Auth)
            }
            _ => Err(fail(&format!("HTTP {status}"))),
        }
    }
}

/// Chặn dữ liệu vô lý trước khi ghi vào database.
fn check(id: &LmsIdentity) -> Result<(), &'static str> {
    let ok = |s: &str, max: usize| !s.trim().is_empty() && s.chars().count() <= max;
    if !ROLES.contains(&id.role.as_str()) {
        return Err("vai trò lạ");
    }
    if !ok(&id.display_name, 120) {
        return Err("tên hiển thị rỗng hoặc quá dài");
    }
    if let Some(o) = &id.organization
        && !(ok(&o.org_id, 200) && ok(&o.name, 300))
    {
        return Err("đơn vị không hợp lệ");
    }
    if id.enrollments.len() > 2_000 {
        return Err("quá nhiều ghi danh");
    }
    for e in &id.enrollments {
        if !(ok(&e.course_id, 200) && ok(&e.course_name, 300)) {
            return Err("khóa học không hợp lệ");
        }
        if !matches!(e.role.as_str(), "learner" | "instructor") {
            return Err("vai trò trong khóa học lạ");
        }
    }
    Ok(())
}

impl LmsClient for HttpLms {
    fn exchange<'a>(
        &'a self,
        code: &'a str,
        verifier: &'a str,
    ) -> BoxFut<'a, Result<LmsIdentity, LmsError>> {
        Box::pin(async move {
            self.call(
                "exchange",
                &ExchangeRequest {
                    code: code.into(),
                    verifier: verifier.into(),
                },
            )
            .await
        })
    }

    fn introspect<'a>(&'a self, lms_user_id: Uuid) -> BoxFut<'a, Result<LmsIdentity, LmsError>> {
        Box::pin(async move {
            let id = self
                .call("introspect", &IntrospectRequest { lms_user_id })
                .await?;
            // Cache hay lỗi ở LMS trả nhầm người ⇒ không được ghi quyền của người khác.
            if id.lms_user_id != lms_user_id {
                tracing::error!("LMS trả lời về một người khác với người được hỏi");
                return Err(LmsError::Unavailable);
            }
            Ok(id)
        })
    }
}
