#![allow(clippy::unwrap_used)]
//! Client thật ↔ LMS giả qua HTTP thật, và các kiểu trả lời hỏng mà LMS thật có thể gây ra.
use std::{path::PathBuf, time::Duration};

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
    response::{IntoResponse, Response},
};
use fake_lms::{Data, FakeLms, Mode, generate, router};
use lms_contract::{LmsClient, LmsError, client::HttpLms, pkce_challenge};
use tower::ServiceExt;
use uuid::Uuid;

const KEY: &str = "test-only-key-not-secret-0123456789";
const KEY2: &str = "test-only-key-number-two-0123456789";
const VERIFIER: &str = "verifier-verifier-verifier";
const STATE: &str = "state-state-state-state";

struct T {
    app: Router,
    base: String,
    path: PathBuf,
    data: Data,
}

impl T {
    fn save(&self) {
        std::fs::write(&self.path, serde_json::to_vec(&self.data).unwrap()).unwrap();
    }
    fn client(&self) -> HttpLms {
        HttpLms::with_timeout(&self.base, KEY, "1", Duration::from_millis(500)).unwrap()
    }
    async fn login(&self, user: &str, password: &str) -> Response {
        let form = format!(
            "state={STATE}&challenge={}&login={user}&password={password}",
            pkce_challenge(VERIFIER)
        );
        self.app
            .clone()
            .oneshot(
                Request::post("/sso/authorize")
                    .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                    .body(Body::from(form))
                    .unwrap(),
            )
            .await
            .unwrap()
    }
    async fn code(&self) -> String {
        let r = self.login("hocvien1", &self.data.users[3].password).await;
        assert_eq!(r.status(), StatusCode::SEE_OTHER);
        let loc = r.headers()[header::LOCATION].to_str().unwrap().to_string();
        let q = loc
            .strip_prefix("https://c.test/auth/callback?code=")
            .unwrap();
        let (code, state) = q.split_once("&state=").unwrap();
        assert_eq!(state, STATE);
        code.into()
    }
}

impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

async fn serve(app: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await });
    format!("http://{addr}")
}

async fn start() -> T {
    let path = std::env::temp_dir().join(format!("fake-lms-{}.json", Uuid::now_v7()));
    let data = generate(2);
    std::fs::write(&path, serde_json::to_vec(&data).unwrap()).unwrap();
    let lms = FakeLms::new(
        path.clone(),
        &format!("1={KEY},2={KEY2}"),
        "https://c.test/auth/callback",
    )
    .unwrap();
    let app = router(lms);
    let base = format!("{}/api/community", serve(app.clone()).await);
    T {
        app,
        base,
        path,
        data,
    }
}

/// Client trỏ vào một máy chủ luôn trả đúng một câu.
async fn answering(st: StatusCode, body: &'static str) -> HttpLms {
    let app = Router::new().fallback(move || async move { (st, body).into_response() });
    HttpLms::with_timeout(&serve(app).await, KEY, "1", Duration::from_millis(500)).unwrap()
}

#[tokio::test]
async fn login_then_exchange_once() {
    let t = start().await;
    let c = t.client();
    let code = t.code().await;
    let id = c.exchange(&code, VERIFIER).await.unwrap();
    assert_eq!(id, t.data.users[3].identity);
    assert_eq!(
        c.exchange(&code, VERIFIER).await,
        Err(LmsError::InvalidCode),
        "code chỉ dùng một lần"
    );
    // Verifier sai, và code đã bị tiêu luôn.
    let code = t.code().await;
    assert_eq!(c.exchange(&code, "khac").await, Err(LmsError::InvalidCode));
    assert_eq!(
        c.exchange(&code, VERIFIER).await,
        Err(LmsError::InvalidCode)
    );
}

#[tokio::test]
async fn introspect_reads_current_state() {
    let mut t = start().await;
    let c = t.client();
    let id = t.data.users[3].identity.lms_user_id;
    assert!(c.introspect(id).await.unwrap().is_active);
    t.data.users[3].identity.is_active = false;
    t.save();
    assert!(!c.introspect(id).await.unwrap().is_active);
    assert_eq!(c.introspect(Uuid::now_v7()).await, Err(LmsError::NotFound));
}

#[tokio::test]
async fn incidents_never_look_like_a_deleted_account() {
    let mut t = start().await;
    let c = t.client();
    let id = t.data.users[3].identity.lms_user_id;
    for (mode, want) in [
        (Mode::Down, LmsError::Unavailable),
        (Mode::Slow, LmsError::Unavailable),
        (Mode::WrongRoute, LmsError::Unavailable),
        // LMS nói rõ "không tìm thấy": client tin, cơ chế tự dừng ở tầng đồng bộ mới là lớp chặn.
        (Mode::Empty, LmsError::NotFound),
    ] {
        t.data.mode = mode;
        t.save();
        assert_eq!(c.introspect(id).await, Err(want), "{mode:?}");
    }
    let dead =
        HttpLms::with_timeout("http://127.0.0.1:1", KEY, "1", Duration::from_millis(500)).unwrap();
    assert_eq!(dead.introspect(id).await, Err(LmsError::Unavailable));
}

#[tokio::test]
async fn signature_and_key_rotation() {
    let t = start().await;
    let id = t.data.users[3].identity.lms_user_id;
    let with = |key: &str, kid: &str| HttpLms::new(&t.base, key, kid).unwrap();
    assert!(
        with(KEY2, "2").introspect(id).await.is_ok(),
        "khóa thứ hai dùng song song"
    );
    assert_eq!(with(KEY2, "1").introspect(id).await, Err(LmsError::Auth));
    assert_eq!(with(KEY, "9").introspect(id).await, Err(LmsError::Auth));
}

#[tokio::test]
async fn malformed_answers_are_an_lms_failure() {
    let id = Uuid::from_u128(1);
    let good = r#"{"lms_user_id":"00000000-0000-0000-0000-000000000001","display_name":"A","role":"learner","is_active":true,"organization":null,"enrollments":[]}"#;
    assert!(
        answering(StatusCode::OK, good)
            .await
            .introspect(id)
            .await
            .is_ok()
    );
    for (st, body) in [
        (StatusCode::OK, "<html>đăng nhập</html>"),
        (StatusCode::OK, "{}"),
        // Thiếu organization / thiếu enrollments: không được hiểu là "không còn quyền".
        (
            StatusCode::OK,
            r#"{"lms_user_id":"00000000-0000-0000-0000-000000000001","display_name":"A","role":"learner","is_active":true,"enrollments":[]}"#,
        ),
        (
            StatusCode::OK,
            r#"{"lms_user_id":"00000000-0000-0000-0000-000000000001","display_name":"A","role":"learner","is_active":true,"organization":null}"#,
        ),
        // Vai trò lạ, tên rỗng, trả nhầm người.
        (
            StatusCode::OK,
            r#"{"lms_user_id":"00000000-0000-0000-0000-000000000001","display_name":"A","role":"root","is_active":true,"organization":null,"enrollments":[]}"#,
        ),
        (
            StatusCode::OK,
            r#"{"lms_user_id":"00000000-0000-0000-0000-000000000001","display_name":" ","role":"learner","is_active":true,"organization":null,"enrollments":[]}"#,
        ),
        (
            StatusCode::OK,
            r#"{"lms_user_id":"00000000-0000-0000-0000-000000000002","display_name":"B","role":"learner","is_active":true,"organization":null,"enrollments":[]}"#,
        ),
        (StatusCode::NOT_FOUND, ""),
        (StatusCode::NOT_FOUND, r#"{"error":"route_not_found"}"#),
        (StatusCode::GONE, r#"{"error":"user_not_found"}"#),
        (StatusCode::FORBIDDEN, r#"{"error":"user_not_found"}"#),
        (StatusCode::TOO_MANY_REQUESTS, ""),
        (StatusCode::BAD_GATEWAY, ""),
    ] {
        assert_eq!(
            answering(st, body).await.introspect(id).await,
            Err(LmsError::Unavailable),
            "{st} {body}"
        );
    }
    let huge: &'static str = Box::leak("x".repeat(600 * 1024).into_boxed_str());
    assert_eq!(
        answering(StatusCode::OK, huge).await.introspect(id).await,
        Err(LmsError::Unavailable)
    );
}

/// Theo chuyển hướng là gửi code và chữ ký cho máy khác.
#[tokio::test]
async fn redirects_are_not_followed() {
    let t = start().await;
    let to = format!("{}/introspect", t.base);
    let app = Router::new().fallback(move || async move {
        (StatusCode::TEMPORARY_REDIRECT, [(header::LOCATION, to)])
    });
    let c = HttpLms::new(&serve(app).await, KEY, "1").unwrap();
    assert_eq!(
        c.introspect(t.data.users[3].identity.lms_user_id).await,
        Err(LmsError::Unavailable)
    );
}

#[test]
fn bad_config_is_refused() {
    assert!(HttpLms::new("https://lms.test/api", KEY, "1").is_ok());
    assert!(
        HttpLms::new("http://lms.test/api", KEY, "1").is_err(),
        "http ngoài máy"
    );
    assert!(HttpLms::new("http://127.0.0.1.lms.test/api", KEY, "1").is_err());
    assert!(
        HttpLms::new("https://lms.test/api", "ngan", "1").is_err(),
        "khóa ngắn"
    );
    assert!(HttpLms::new("https://lms.test/api", KEY, "a\nb").is_err());
}

#[tokio::test]
async fn passwords_are_required_and_guessing_is_limited() {
    let t = start().await;
    let good = t.data.users[3].password.clone();
    assert_eq!(
        t.login("hocvien1", "").await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        t.login("khong-co", "").await.status(),
        StatusCode::UNAUTHORIZED
    );
    for _ in 0..9 {
        assert_eq!(
            t.login("hocvien1", "sai").await.status(),
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(
        t.login("hocvien1", &good).await.status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    // Tài khoản khác không bị vạ lây.
    assert_eq!(
        t.login("hocvien2", &t.data.users[4].password)
            .await
            .status(),
        StatusCode::SEE_OTHER
    );
}

#[tokio::test]
async fn page_rejects_injected_parameters() {
    let t = start().await;
    let get = |uri: &'static str| {
        t.app
            .clone()
            .oneshot(Request::get(uri).body(Body::empty()).unwrap())
    };
    let ok = get("/sso/authorize?state=state-state-state-state&challenge=challenge-challenge")
        .await
        .unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    let bad = get("/sso/authorize?state=%22%3E%3Cscript%3Ealert(1)%3C/script%3E&challenge=challenge-challenge").await.unwrap();
    assert_eq!(bad.status(), StatusCode::BAD_REQUEST);
}
