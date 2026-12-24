//! LMS giả cho staging và e2e: trang đăng nhập + database có các view `community_export`. KHÔNG nằm trong gói production.
//! Mô phỏng sự cố hay đổi ghi danh bằng cách sửa thẳng database này.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

use axum::{
    Form, Router,
    extract::{Path, Query, State},
    http::{HeaderValue, StatusCode, header},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use lms_contract::code_hash;
use serde::Deserialize;
use sqlx::PgPool;
use subtle::ConstantTimeEq;
use uuid::Uuid;

/// Sai quá chừng này lần trong 15 phút thì khóa tạm tên đăng nhập đó.
const MAX_FAILS: u32 = 10;
/// Trần số lần sai của cả trang mỗi phút: chặn dò nhiều tên cùng lúc.
const MAX_FAILS_ALL: u32 = 60;

#[derive(Default)]
struct Fails {
    by_login: HashMap<String, (u32, Instant)>,
    all: Option<(u32, Instant)>,
}

pub struct FakeLms {
    pool: PgPool,
    callback: String,
    fails: Mutex<Fails>,
}

/// Dựng database trống và tạo tài khoản thử. Trả (tên đăng nhập, mật khẩu).
pub async fn init(pool: &PgPool, learners: usize) -> Result<Vec<(String, String)>, sqlx::Error> {
    let mut tx = pool.begin().await?;
    sqlx::raw_sql(include_str!("../schema.sql"))
        .execute(&mut *tx)
        .await?;
    sqlx::raw_sql(include_str!("../../../deploy/lms/community_export.sql"))
        .execute(&mut *tx)
        .await?;
    sqlx::raw_sql(
        "INSERT INTO fake_lms.organizations VALUES ('staging-don-vi-1', 'Công ty Thử Nghiệm');
         INSERT INTO fake_lms.courses VALUES ('staging-khoa-0', 'ISO 27001 – Đánh giá viên nội bộ'),
           ('staging-khoa-1', 'ISO 9001 – Nhận thức chung'), ('staging-khoa-2', 'An toàn thông tin cơ bản');",
    )
    .execute(&mut *tx)
    .await?;
    let mut people = vec![
        (
            "quantri".to_string(),
            "Quản trị Thử".to_string(),
            "lms_admin",
            false,
        ),
        (
            "giangvien".into(),
            "Giảng viên Thử".into(),
            "instructor",
            false,
        ),
        (
            "quanly".into(),
            "Quản lý Đơn vị Thử".into(),
            "org_manager",
            true,
        ),
    ];
    people.extend((1..=learners).map(|i| {
        (
            format!("hocvien{i}"),
            format!("Học viên Thử {i}"),
            "learner",
            i % 2 == 0,
        )
    }));
    let mut out = vec![];
    for (i, (login, name, role, org)) in people.into_iter().enumerate() {
        let password = random();
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO fake_lms.accounts(login, password, full_name, role, organization_id)
             VALUES ($1, $2, $3, $4, CASE WHEN $5 THEN 'staging-don-vi-1' END) RETURNING id",
        )
        .bind(&login)
        .bind(&password)
        .bind(name)
        .bind(role)
        .bind(org)
        .fetch_one(&mut *tx)
        .await?;
        // Mọi người (trừ quản trị) học khóa 0 và một khóa khác; cứ 10 người có một người đã hết hạn khóa 0.
        if role != "lms_admin" {
            sqlx::query(
                "INSERT INTO fake_lms.enrollments VALUES ($1, 'staging-khoa-0', $2, $3), ($1, 'staging-khoa-' || $4, $2, true)",
            )
            .bind(id)
            .bind(if role == "instructor" { role } else { "learner" })
            .bind(i % 10 != 9)
            .bind((1 + i % 2).to_string())
            .execute(&mut *tx)
            .await?;
        }
        out.push((login, password));
    }
    tx.commit().await?;
    Ok(out)
}

impl FakeLms {
    pub fn new(pool: PgPool, callback: &str) -> Result<Self, String> {
        if !callback.starts_with("https://") && !callback.starts_with("http://127.0.0.1") {
            return Err("COMMUNITY_CALLBACK_URL phải là https".into());
        }
        Ok(Self {
            pool,
            callback: callback.into(),
            fails: Mutex::default(),
        })
    }

    /// Ok(None) = sai; Err = bị khóa tạm vì sai quá nhiều.
    async fn check_login(&self, login: &str, password: &str) -> Result<Option<Uuid>, ()> {
        let found: Option<(Uuid, String)> =
            sqlx::query_as("SELECT id, password FROM fake_lms.accounts WHERE login = $1")
                .bind(login)
                .fetch_optional(&self.pool)
                .await
                .map_err(|e| tracing::error!(error = %e, "không đọc được tài khoản"))?;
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
        let want = found.as_ref().map_or("", |u| u.1.as_str());
        if !want.is_empty() && bool::from(want.as_bytes().ct_eq(password.as_bytes())) {
            f.by_login.remove(login);
            return Ok(found.map(|u| u.0));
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

    async fn issue(&self, user: Uuid, challenge: &str) -> Result<String, sqlx::Error> {
        let code = random();
        sqlx::query("DELETE FROM community_export.sso_codes WHERE expires_at < now()")
            .execute(&self.pool)
            .await?;
        sqlx::query("INSERT INTO community_export.sso_codes(code_hash, lms_user_id, challenge) VALUES ($1, $2, $3)")
            .bind(code_hash(&code))
            .bind(user)
            .bind(challenge)
            .execute(&self.pool)
            .await?;
        Ok(code)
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

pub fn router(lms: FakeLms) -> Router {
    Router::new()
        .route("/sso/authorize", get(form).post(submit))
        .route("/api/v1/me", get(me))
        .route("/api/v1/pages/courses", get(courses))
        .route("/storage/public/course-thumbnails/{*path}", get(thumbnail))
        .route("/healthz", get(async || "ok"))
        .layer(axum::extract::DefaultBodyLimit::max(16 * 1024))
        .with_state(Arc::new(lms))
}

/// Như `/api/v1/me` của LMS thật (kiểm trên máy thật 2026-12-24): chưa đăng nhập thì 200 `{"user":null}`, không phải 401. Cookie phiên của LMS giả chính là mật khẩu tài khoản thử.
async fn me(State(s): State<Arc<FakeLms>>, h: axum::http::HeaderMap) -> Response {
    let token = h
        .get(header::COOKIE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("lms_session="))
        .unwrap_or_default();
    match sqlx::query_scalar::<_, Uuid>(
        "SELECT id FROM fake_lms.accounts WHERE password = $1 AND password <> ''",
    )
    .bind(token)
    .fetch_optional(&s.pool)
    .await
    {
        Ok(Some(id)) => (
            [(header::CONTENT_TYPE, "application/json")],
            format!(r#"{{"user":{{"id":"{id}","profile":{{"id":"{id}"}}}}}}"#),
        )
            .into_response(),
        Ok(None) => (
            [(header::CONTENT_TYPE, "application/json")],
            r#"{"user":null}"#,
        )
            .into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

/// Như danh sách công khai của LMS thật: chỉ khóa đã phát hành.
async fn courses(State(s): State<Arc<FakeLms>>) -> Response {
    let body: Result<String, _> = sqlx::query_scalar(
        "SELECT json_build_object('published', coalesce(json_agg(json_build_object('id', id, 'title', name, 'status', 'published',
           'thumbnail_path', thumbnail_path)), '[]'))::text FROM fake_lms.courses WHERE published",
    )
    .fetch_one(&s.pool)
    .await;
    match body {
        Ok(b) => ([(header::CONTENT_TYPE, "application/json")], b).into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
}

async fn thumbnail(State(s): State<Arc<FakeLms>>, Path(path): Path<String>) -> Response {
    let bytes: Result<Option<Vec<u8>>, _> =
        sqlx::query_scalar("SELECT bytes FROM fake_lms.thumbnails WHERE path = $1")
            .bind(path)
            .fetch_optional(&s.pool)
            .await;
    match bytes {
        Ok(Some(b)) => ([(header::CONTENT_TYPE, "image/webp")], b).into_response(),
        Ok(None) => StatusCode::NOT_FOUND.into_response(),
        Err(_) => StatusCode::INTERNAL_SERVER_ERROR.into_response(),
    }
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
    match s.check_login(&f.login, &f.password).await {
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
        Ok(Some(user)) => match s.issue(user, &f.challenge).await {
            Ok(code) => (
                StatusCode::SEE_OTHER,
                [(
                    header::LOCATION,
                    format!("{}?code={code}&state={}", s.callback, f.state),
                )],
            )
                .into_response(),
            Err(e) => {
                tracing::error!(error = %e, "không ghi được mã đăng nhập");
                StatusCode::INTERNAL_SERVER_ERROR.into_response()
            }
        },
    }
}
