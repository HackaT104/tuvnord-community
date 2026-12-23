//! LMS giả cho staging và e2e: trang đăng nhập + hai API theo hợp đồng `lms-contract`. KHÔNG nằm trong gói production.
//!
//! Tài khoản nằm trong một tệp JSON, đọc lại mỗi yêu cầu: sửa tệp là mô phỏng được việc LMS khóa người, đổi ghi danh hay
//! gặp sự cố (`mode`), và khởi động lại không làm mất ai.
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Form, Json, Router,
    body::Bytes,
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use lms_contract::{
    ERR_INVALID_CODE, ERR_UNAUTHORIZED, ERR_USER_NOT_FOUND, Enrollment, ErrorBody, ExchangeRequest,
    HEADER_KEY_ID, HEADER_NONCE, HEADER_SIGNATURE, HEADER_TIMESTAMP, IntrospectRequest,
    LmsIdentity, Organization,
    hmac_auth::{Verifier, request_payload},
    now_secs, pkce_challenge,
};
use serde::{Deserialize, Serialize};
use subtle::ConstantTimeEq;
use uuid::Uuid;

/// Code SSO sống tối đa chừng này giây.
const CODE_TTL: Duration = Duration::from_secs(60);
/// Sai quá chừng này lần trong 15 phút thì khóa tạm tên đăng nhập đó.
const MAX_FAILS: u32 = 10;
/// Trần số lần sai của cả trang mỗi phút: chặn dò nhiều tên cùng lúc.
const MAX_FAILS_ALL: u32 = 60;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mode {
    #[default]
    Ok,
    /// Mọi lời gọi API trả 500.
    Down,
    /// Trả lời sau 30 giây.
    Slow,
    /// Báo "không tìm thấy" cho tất cả (database LMS rỗng).
    Empty,
    /// 404 HTML như khi proxy cấu hình sai.
    WrongRoute,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Account {
    pub login: String,
    pub password: String,
    pub identity: LmsIdentity,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Data {
    #[serde(default)]
    pub mode: Mode,
    pub users: Vec<Account>,
}

struct Issued {
    user: Uuid,
    challenge: String,
    at: Instant,
}

#[derive(Default)]
struct Fails {
    by_login: HashMap<String, (u32, Instant)>,
    all: Option<(u32, Instant)>,
}

pub struct FakeLms {
    users: PathBuf,
    keys: HashMap<String, Verifier>,
    callback: String,
    codes: Mutex<HashMap<String, Issued>>,
    fails: Mutex<Fails>,
}

impl FakeLms {
    /// `keys`: `id=khóa` cách nhau bằng dấu phẩy; hai khóa cùng lúc để thử việc đổi khóa.
    pub fn new(users: PathBuf, keys: &str, callback: &str) -> Result<Self, String> {
        let keys: HashMap<_, _> = keys
            .split(',')
            .map(|kv| {
                let (id, key) = kv
                    .split_once('=')
                    .ok_or("LMS_HMAC_KEYS phải có dạng id=khóa")?;
                if key.len() < 32 {
                    return Err("khóa HMAC phải có ít nhất 32 ký tự");
                }
                Ok((id.to_string(), Verifier::new(key.as_bytes())))
            })
            .collect::<Result<_, _>>()?;
        if !callback.starts_with("https://") && !callback.starts_with("http://127.0.0.1") {
            return Err("COMMUNITY_CALLBACK_URL phải là https".into());
        }
        let s = Self {
            users,
            keys,
            callback: callback.into(),
            codes: Mutex::default(),
            fails: Mutex::default(),
        };
        s.data()?;
        Ok(s)
    }

    fn data(&self) -> Result<Data, String> {
        let raw =
            std::fs::read(&self.users).map_err(|e| format!("không đọc được tệp tài khoản: {e}"))?;
        serde_json::from_slice(&raw).map_err(|e| format!("tệp tài khoản sai định dạng: {e}"))
    }

    /// Ok(None) = sai; Err = bị khóa tạm vì sai quá nhiều.
    fn check_login(&self, login: &str, password: &str) -> Result<Option<Uuid>, ()> {
        let users = self.data().map(|d| d.users).unwrap_or_default();
        let found = users.iter().find(|u| u.login == login);
        let mut f = self.fails.lock().map_err(|_| ())?;
        let recent = |e: Option<&(u32, Instant)>, secs| {
            e.filter(|(_, t)| t.elapsed() < Duration::from_secs(secs))
                .map_or(0, |(n, _)| *n)
        };
        let (mine, all) = (
            recent(f.by_login.get(login), 900),
            recent(f.all.as_ref(), 60),
        );
        if mine >= MAX_FAILS || all >= MAX_FAILS_ALL {
            return Err(());
        }
        // So với chuỗi rỗng khi không có tên này; mật khẩu rỗng không bao giờ đúng.
        let want = found.map_or("", |u| u.password.as_str());
        if !want.is_empty() && bool::from(want.as_bytes().ct_eq(password.as_bytes())) {
            f.by_login.remove(login);
            return Ok(found.map(|u| u.identity.lms_user_id));
        }
        let bump = |n: u32, e: Option<&(u32, Instant)>| {
            (
                n + 1,
                if n == 0 {
                    Instant::now()
                } else {
                    e.map_or_else(Instant::now, |x| x.1)
                },
            )
        };
        let all_new = bump(all, f.all.as_ref());
        f.all = Some(all_new);
        if found.is_some() {
            let v = bump(mine, f.by_login.get(login));
            f.by_login.insert(login.into(), v);
        }
        Ok(None)
    }

    fn issue(&self, user: Uuid, challenge: &str) -> Option<String> {
        let code = random();
        let mut c = self.codes.lock().ok()?;
        c.retain(|_, i| i.at.elapsed() < CODE_TTL);
        c.insert(
            code.clone(),
            Issued {
                user,
                challenge: challenge.into(),
                at: Instant::now(),
            },
        );
        Some(code)
    }
}

fn random() -> String {
    use rand::{Rng, distr::Alphanumeric};
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(24)
        .map(char::from)
        .collect()
}

pub fn generate(learners: usize) -> Data {
    let course = |i: usize, role: &str, active| Enrollment {
        course_id: format!("staging-khoa-{i}"),
        course_name: [
            "ISO 27001 – Đánh giá viên nội bộ",
            "ISO 9001 – Nhận thức chung",
            "An toàn thông tin cơ bản",
        ][i % 3]
            .into(),
        role: role.into(),
        active,
    };
    let acc = |login: String, name: String, role: &str, org: bool, enrollments| Account {
        login,
        password: random(),
        identity: LmsIdentity {
            lms_user_id: Uuid::now_v7(),
            display_name: name,
            role: role.into(),
            is_active: true,
            organization: org.then(|| Organization {
                org_id: "staging-don-vi-1".into(),
                name: "Công ty Thử Nghiệm".into(),
            }),
            enrollments,
        },
    };
    let mut users = vec![
        acc(
            "quantri".into(),
            "Quản trị Thử".into(),
            "lms_admin",
            false,
            vec![],
        ),
        acc(
            "giangvien".into(),
            "Giảng viên Thử".into(),
            "instructor",
            false,
            vec![course(0, "instructor", true), course(1, "instructor", true)],
        ),
        acc(
            "quanly".into(),
            "Quản lý Đơn vị Thử".into(),
            "org_manager",
            true,
            vec![course(0, "learner", true)],
        ),
    ];
    users.extend((1..=learners).map(|i| {
        // Cứ 10 người có một người đã hết hạn ghi danh.
        acc(
            format!("hocvien{i}"),
            format!("Học viên Thử {i}"),
            "learner",
            i % 2 == 0,
            vec![
                course(0, "learner", i % 10 != 0),
                course(i % 3, "learner", true),
            ],
        )
    }));
    // Một người không được có hai dòng cho cùng một khóa.
    for u in &mut users {
        let mut seen = std::collections::HashSet::new();
        u.identity
            .enrollments
            .retain(|e| seen.insert(e.course_id.clone()));
    }
    Data {
        mode: Mode::Ok,
        users,
    }
}

pub fn router(lms: FakeLms) -> Router {
    Router::new()
        .route("/sso/authorize", get(form).post(submit))
        .route("/api/community/exchange", post(exchange))
        .route("/api/community/introspect", post(introspect))
        .route("/healthz", get(async || "ok"))
        .layer(axum::extract::DefaultBodyLimit::max(16 * 1024))
        .with_state(Arc::new(lms))
}

#[derive(Deserialize)]
struct Start {
    #[serde(default)]
    state: String,
    #[serde(default)]
    challenge: String,
}
#[derive(Deserialize)]
struct Login {
    state: String,
    challenge: String,
    login: String,
    password: String,
}

/// Giá trị do Community sinh; chặn mọi ký tự lạ nên an toàn cả trong HTML lẫn URL.
fn token_ok(s: &str) -> bool {
    (16..=200).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn page(s: &FakeLms, st: StatusCode, state: &str, challenge: &str, msg: &str) -> Response {
    let body = format!(
        r#"<!doctype html><html lang="vi"><meta charset="utf-8"><meta name="viewport" content="width=device-width"><title>LMS giả (môi trường thử)</title>
<h1>LMS giả (môi trường thử)</h1>
<p><strong>Chỉ dùng tài khoản thử được cấp. Không nhập mật khẩu LMS thật.</strong></p>
<p role="alert">{msg}</p>
<form method="post"><input type="hidden" name="state" value="{state}"><input type="hidden" name="challenge" value="{challenge}">
<p><label>Tên tài khoản thử <input name="login" required autocomplete="off"></label></p>
<p><label>Mật khẩu thử <input name="password" type="password" required autocomplete="off"></label></p>
<button>Đăng nhập</button></form></html>"#
    );
    let origin: String = s
        .callback
        .splitn(4, '/')
        .take(3)
        .collect::<Vec<_>>()
        .join("/");
    let mut r = (st, Html(body)).into_response();
    let h = r.headers_mut();
    // Trình duyệt áp form-action cho cả địa chỉ được chuyển hướng tới sau khi gửi form.
    if let Ok(v) = HeaderValue::from_str(&format!(
        "default-src 'none'; form-action 'self' {origin}; frame-ancestors 'none'"
    )) {
        h.insert(header::CONTENT_SECURITY_POLICY, v);
    }
    h.insert(
        "x-robots-tag",
        HeaderValue::from_static("noindex, nofollow"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    r
}

async fn form(State(s): State<Arc<FakeLms>>, Query(q): Query<Start>) -> Response {
    if !token_ok(&q.state) || !token_ok(&q.challenge) {
        return (
            StatusCode::BAD_REQUEST,
            "Hãy bắt đầu đăng nhập từ Community",
        )
            .into_response();
    }
    page(&s, StatusCode::OK, &q.state, &q.challenge, "")
}

async fn submit(State(s): State<Arc<FakeLms>>, Form(f): Form<Login>) -> Response {
    if !token_ok(&f.state) || !token_ok(&f.challenge) {
        return (
            StatusCode::BAD_REQUEST,
            "Hãy bắt đầu đăng nhập từ Community",
        )
            .into_response();
    }
    match s.check_login(&f.login, &f.password) {
        Err(()) => page(
            &s,
            StatusCode::TOO_MANY_REQUESTS,
            &f.state,
            &f.challenge,
            "Sai quá nhiều lần, hãy thử lại sau 15 phút.",
        ),
        Ok(None) => page(
            &s,
            StatusCode::UNAUTHORIZED,
            &f.state,
            &f.challenge,
            "Sai tên tài khoản hoặc mật khẩu thử.",
        ),
        Ok(Some(user)) => match s.issue(user, &f.challenge) {
            Some(code) => (
                StatusCode::SEE_OTHER,
                [(
                    header::LOCATION,
                    format!("{}?code={code}&state={}", s.callback, f.state),
                )],
            )
                .into_response(),
            None => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
        },
    }
}

fn err(st: StatusCode, code: &str) -> Response {
    (st, Json(ErrorBody { error: code.into() })).into_response()
}

/// Kiểm chữ ký rồi áp chế độ sự cố.
async fn guard(s: &FakeLms, action: &str, h: &HeaderMap, body: &[u8]) -> Result<Data, Response> {
    let get = |k: &str| h.get(k).and_then(|v| v.to_str().ok()).unwrap_or_default();
    let ok = s.keys.get(get(HEADER_KEY_ID)).is_some_and(|v| {
        get(HEADER_TIMESTAMP).parse().is_ok_and(|ts| {
            v.verify(
                ts,
                get(HEADER_NONCE),
                &request_payload(action, body),
                get(HEADER_SIGNATURE),
                now_secs(),
            )
            .inspect_err(|e| tracing::warn!(action, ?e, "từ chối chữ ký"))
            .is_ok()
        })
    });
    if !ok {
        return Err(err(StatusCode::UNAUTHORIZED, ERR_UNAUTHORIZED));
    }
    let data = s.data().map_err(|e| {
        tracing::error!(e);
        err(StatusCode::INTERNAL_SERVER_ERROR, "internal")
    })?;
    match data.mode {
        Mode::Down => Err(err(StatusCode::INTERNAL_SERVER_ERROR, "internal")),
        Mode::WrongRoute => {
            Err((StatusCode::NOT_FOUND, Html("<h1>404 Not Found</h1>")).into_response())
        }
        Mode::Slow => {
            tokio::time::sleep(Duration::from_secs(30)).await;
            Ok(data)
        }
        Mode::Ok | Mode::Empty => Ok(data),
    }
}

fn find(data: Data, id: Uuid) -> Option<LmsIdentity> {
    if data.mode == Mode::Empty {
        return None;
    }
    data.users
        .into_iter()
        .map(|u| u.identity)
        .find(|u| u.lms_user_id == id)
}

async fn exchange(State(s): State<Arc<FakeLms>>, h: HeaderMap, body: Bytes) -> Response {
    let data = match guard(&s, "exchange", &h, &body).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let invalid = || err(StatusCode::BAD_REQUEST, ERR_INVALID_CODE);
    let Ok(q) = serde_json::from_slice::<ExchangeRequest>(&body) else {
        return invalid();
    };
    // Lấy ra là xóa luôn: code chỉ dùng một lần, kể cả khi verifier sai.
    let Some(i) = s.codes.lock().ok().and_then(|mut c| c.remove(&q.code)) else {
        return invalid();
    };
    if i.at.elapsed() >= CODE_TTL || pkce_challenge(&q.verifier) != i.challenge {
        return invalid();
    }
    find(data, i.user).map_or_else(invalid, |u| Json(u).into_response())
}

async fn introspect(State(s): State<Arc<FakeLms>>, h: HeaderMap, body: Bytes) -> Response {
    let data = match guard(&s, "introspect", &h, &body).await {
        Ok(d) => d,
        Err(r) => return r,
    };
    let Ok(q) = serde_json::from_slice::<IntrospectRequest>(&body) else {
        return err(StatusCode::BAD_REQUEST, "bad_request");
    };
    find(data, q.lms_user_id).map_or_else(
        || err(StatusCode::NOT_FOUND, ERR_USER_NOT_FOUND),
        |u| Json(u).into_response(),
    )
}
