#![allow(clippy::unwrap_used)]
//! Cầu đăng nhập ↔ LMS giả (HTTP thật) ↔ PostgreSQL thật với đúng role `community_sso`.
use axum::{
    Router,
    body::{Body, to_bytes},
    http::{HeaderMap, Request, StatusCode, header},
    routing::get,
};
use community_sso::{Config, Mode, Sso, router};
use fake_lms::{FakeLms, init};
use lms_contract::{LmsClient, db::DbLms, pkce_challenge};
use sqlx::{Executor, PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;
use uuid::Uuid;

const VERIFIER: &str = "verifier-verifier-verifier";
const STATE: &str = "state-state-state-state";
const CALLBACK: &str = "https://c.test/auth/callback";

struct T {
    admin: PgPool,
    hp: String,
    db: String,
    me: String,
    accounts: Vec<(String, String)>,
}

async fn serve(app: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await });
    format!("http://{addr}/api/v1/me")
}

async fn start() -> Option<T> {
    let (Ok(admin), Ok(hp)) = (
        std::env::var("TEST_ADMIN_URL"),
        std::env::var("TEST_HOST_PORT"),
    ) else {
        assert!(
            std::env::var("CI").is_err(),
            "CI phải có TEST_ADMIN_URL và TEST_HOST_PORT"
        );
        eprintln!("SKIPPED sso tests: env not set");
        return None;
    };
    let db = format!("sso_{}", Uuid::now_v7().simple());
    PgPool::connect(&admin)
        .await
        .unwrap()
        .execute(format!("CREATE DATABASE {db}").as_str())
        .await
        .unwrap();
    let admin = PgPoolOptions::new()
        .max_connections(3)
        .connect(&format!("postgres://postgres@{hp}/{db}"))
        .await
        .unwrap();
    let accounts = init(&admin, 2).await.unwrap();
    let me = serve(fake_lms::router(
        FakeLms::new(admin.clone(), CALLBACK).unwrap(),
    ))
    .await;
    Some(T {
        admin,
        hp,
        db,
        me,
        accounts,
    })
}

impl T {
    fn pool(&self) -> PgPool {
        PgPoolOptions::new()
            .max_connections(1)
            .connect_lazy(&format!("postgres://community_sso@{}/{}", self.hp, self.db))
            .unwrap()
    }
    fn cfg(&self, mode: Mode, me: &str, me_id: &str) -> Config {
        Config {
            pool: self.pool(),
            avatars: None,
            me_url: me.into(),
            me_id: me_id.into(),
            cookie: "lms_session".into(),
            login_url: "https://lms.test/login".into(),
            callback: CALLBACK.into(),
            mode,
        }
    }
    fn app(&self, mode: Mode) -> Router {
        router(Sso::new(self.cfg(mode, &self.me, "/user/profile/id")).unwrap())
    }
    fn session(&self, login: &str) -> String {
        let p = &self.accounts.iter().find(|a| a.0 == login).unwrap().1;
        format!("khac=1; lms_session={p}; nua=2")
    }
    async fn id(&self, login: &str) -> Uuid {
        sqlx::query_scalar("SELECT id FROM fake_lms.accounts WHERE login = $1")
            .bind(login)
            .fetch_one(&self.admin)
            .await
            .unwrap()
    }
    async fn codes(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM community_export.sso_codes")
            .fetch_one(&self.admin)
            .await
            .unwrap()
    }
}

async fn go(
    app: &Router,
    cookie: Option<&str>,
    extra: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let uri = format!(
        "/sso/authorize?state={STATE}&challenge={}",
        pkce_challenge(VERIFIER)
    );
    raw(app, &uri, cookie, extra).await
}
async fn raw(
    app: &Router,
    uri: &str,
    cookie: Option<&str>,
    extra: &[(&str, &str)],
) -> (StatusCode, HeaderMap, String) {
    let mut r = Request::get(uri).header("host", "lms.test");
    if let Some(c) = cookie {
        r = r.header(header::COOKIE, c);
    }
    for (k, v) in extra {
        r = r.header(*k, *v);
    }
    let r = app
        .clone()
        .oneshot(r.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let (p, b) = r.into_parts();
    let b = to_bytes(b, 1 << 20).await.unwrap();
    (p.status, p.headers, String::from_utf8(b.to_vec()).unwrap())
}

#[tokio::test]
async fn existing_lms_session_becomes_a_code_community_accepts() {
    let Some(t) = start().await else { return };
    let nav = [
        ("sec-fetch-mode", "navigate"),
        ("sec-fetch-dest", "document"),
    ];
    let (st, h, b) = go(&t.app(Mode::All), Some(&t.session("hocvien1")), &nav).await;
    assert_eq!(st, StatusCode::SEE_OTHER, "{b}");
    assert_eq!(h[header::CACHE_CONTROL], "no-store");
    let loc = h[header::LOCATION].to_str().unwrap();
    let (code, state) = loc
        .strip_prefix(&format!("{CALLBACK}?code="))
        .unwrap()
        .split_once("&state=")
        .unwrap();
    assert_eq!(state, STATE);
    let lms = DbLms::new(&format!("postgres://community_reader@{}/{}", t.hp, t.db)).unwrap();
    let who = lms.exchange(code, VERIFIER).await.unwrap();
    assert_eq!(who.lms_user_id, t.id("hocvien1").await);
}

#[tokio::test]
async fn no_session_is_sent_to_the_lms_login_page() {
    let Some(t) = start().await else { return };
    let app = t.app(Mode::All);
    for c in [
        None,
        Some("lms_session="),
        Some("lms_session=sai"),
        Some("lms_session2=x"),
    ] {
        let (st, h, _) = go(&app, c, &[]).await;
        assert_eq!(st, StatusCode::SEE_OTHER, "{c:?}");
        assert_eq!(h[header::LOCATION], "https://lms.test/login", "{c:?}");
        assert_eq!(h[header::CACHE_CONTROL], "no-store");
    }
    assert_eq!(t.codes().await, 0);
}

#[tokio::test]
async fn off_and_pilot_limit_who_gets_in() {
    let Some(t) = start().await else { return };
    let one = t.id("hocvien1").await;
    let pilot = Mode::parse("pilot", &format!(" {one} ,")).unwrap();
    let app = t.app(pilot);
    assert_eq!(
        go(&app, Some(&t.session("hocvien2")), &[]).await.0,
        StatusCode::FORBIDDEN
    );
    for m in ["off", "", "ALL"] {
        let app = t.app(Mode::parse(m, "").unwrap());
        assert_eq!(
            go(&app, Some(&t.session("hocvien1")), &[]).await.0,
            StatusCode::FORBIDDEN,
            "{m}"
        );
    }
    assert_eq!(t.codes().await, 0);
    assert_eq!(
        go(&app, Some(&t.session("hocvien1")), &[]).await.0,
        StatusCode::SEE_OTHER
    );
    assert!(Mode::parse("pilot", "khong-phai-uuid").is_err());
}

#[tokio::test]
async fn scripts_on_the_lms_origin_and_bad_parameters_are_refused() {
    let Some(t) = start().await else { return };
    let (app, me) = (t.app(Mode::All), t.session("hocvien1"));
    for bad in [
        [("sec-fetch-mode", "cors"), ("sec-fetch-dest", "empty")],
        [("sec-fetch-mode", "navigate"), ("sec-fetch-dest", "iframe")],
        [("sec-fetch-mode", "no-cors"), ("sec-fetch-dest", "image")],
    ] {
        assert_eq!(
            go(&app, Some(&me), &bad).await.0,
            StatusCode::FORBIDDEN,
            "{bad:?}"
        );
    }
    let ok = "a".repeat(20);
    for q in [
        String::new(),
        format!("?state={ok}"),
        format!("?state=ngan&challenge={ok}"),
        format!("?state={ok}%22%3E&challenge={ok}"),
        format!("?state={ok}&challenge={ok}%0d%0aX:1"),
    ] {
        let (st, _, b) = raw(&app, &format!("/sso/authorize{q}"), Some(&me), &[]).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{q}");
        assert!(!b.contains(&ok));
    }
    assert_eq!(t.codes().await, 0);
}

#[tokio::test]
async fn lms_trouble_never_lets_anyone_in() {
    let Some(t) = start().await else { return };
    let answer = |st: StatusCode, body: &'static str| {
        serve(Router::new().route("/api/v1/me", get(async move || (st, body))))
    };
    for (st, body) in [
        (StatusCode::INTERNAL_SERVER_ERROR, "{}"),
        (StatusCode::OK, "<html>"),
        (StatusCode::OK, "null"),
        (StatusCode::OK, r#"{"id":"abc"}"#),
        (StatusCode::FOUND, ""),
    ] {
        let me = answer(st, body).await;
        let app = router(Sso::new(t.cfg(Mode::All, &me, "/id")).unwrap());
        assert_eq!(
            go(&app, Some("lms_session=x"), &[]).await.0,
            StatusCode::BAD_GATEWAY,
            "{st} {body}"
        );
    }
    let app = router(Sso::new(t.cfg(Mode::All, "http://127.0.0.1:1/me", "/id")).unwrap());
    assert_eq!(
        go(&app, Some("lms_session=x"), &[]).await.0,
        StatusCode::BAD_GATEWAY
    );
    assert_eq!(t.codes().await, 0);
}

/// Trường hợp do phiên cài đặt trên VPS báo về; thân phản hồi đầu tiên là của LMS thật.
#[tokio::test]
async fn null_user_means_not_signed_in() {
    let Some(t) = start().await else { return };
    for (body, want) in [
        (r#"{"user":null}"#, StatusCode::SEE_OTHER),
        // Sai cấu trúc vẫn là lỗi, không được hiểu là chưa đăng nhập.
        ("{}", StatusCode::BAD_GATEWAY),
        (r#"{"user":{}}"#, StatusCode::BAD_GATEWAY),
        (r#"{"user":{"profile":null}}"#, StatusCode::BAD_GATEWAY),
        (
            r#"{"user":{"id":"abc","profile":{"id":"abc"}}}"#,
            StatusCode::BAD_GATEWAY,
        ),
    ] {
        let me = serve(Router::new().route("/api/v1/me", get(async move || body))).await;
        for pointer in ["/user/id", "/user/profile/id"] {
            let app = router(Sso::new(t.cfg(Mode::All, &me, pointer)).unwrap());
            assert_eq!(
                go(&app, Some("lms_session=x"), &[]).await.0,
                want,
                "{pointer} {body}"
            );
        }
    }
    assert_eq!(t.codes().await, 0);
}

#[tokio::test]
async fn only_the_session_cookie_reaches_the_lms_and_nested_id_works() {
    let Some(t) = start().await else { return };
    let id = t.id("hocvien1").await;
    let me = serve(Router::new().route(
        "/api/v1/me",
        get(async move |h: HeaderMap| {
            assert_eq!(h[header::COOKIE], "lms_session=abc");
            assert_eq!(h[header::HOST], "lms.test");
            format!(r#"{{"user":{{"id":"{id}"}}}}"#)
        }),
    ))
    .await;
    let app = router(Sso::new(t.cfg(Mode::All, &me, "/user/id")).unwrap());
    let (st, _, b) = go(&app, Some("a=b; lms_session=abc; c=d"), &[]).await;
    assert_eq!(st, StatusCode::SEE_OTHER, "{b}");
}

#[tokio::test]
async fn sso_role_cannot_read_people_or_codes() {
    let Some(t) = start().await else { return };
    let p = t.pool();
    for q in [
        "SELECT * FROM community_export.users",
        "SELECT * FROM community_export.enrollments",
        "SELECT lms_user_id FROM community_export.sso_codes",
        "UPDATE community_export.sso_codes SET challenge = ''",
        "SELECT * FROM fake_lms.accounts",
    ] {
        let e = p.execute(q).await.unwrap_err().to_string();
        assert!(e.contains("permission denied"), "{q}: {e}");
    }
}

/// Supabase: `postgres` có CREATEROLE nhưng không phải superuser.
#[tokio::test]
async fn export_sql_runs_as_a_non_superuser_owner() {
    let Some(t) = start().await else { return };
    let owner = format!("own_{}", Uuid::now_v7().simple());
    // Role là của cả cluster nên chạy trong transaction rồi hoàn tác.
    let mut tx = t.admin.begin().await.unwrap();
    tx.execute(format!(
        "DROP SCHEMA community_export CASCADE; ALTER ROLE community_reader RENAME TO reader_{owner}; ALTER ROLE community_sso RENAME TO sso_{owner};
         CREATE ROLE {owner} CREATEROLE BYPASSRLS; GRANT CREATE ON DATABASE {} TO {owner}; GRANT ALL ON SCHEMA fake_lms TO {owner}; SET LOCAL ROLE {owner};
         CREATE SCHEMA community_export; CREATE VIEW community_export.users AS SELECT 1 AS x; CREATE VIEW community_export.enrollments AS SELECT 1 AS x;",
        t.db
    ).as_str()).await.unwrap();
    for _ in 0..2 {
        tx.execute(include_str!("../../../deploy/lms/community_export.sql"))
            .await
            .unwrap();
    }
    tx.rollback().await.unwrap();
}

#[test]
fn config_refuses_unsafe_addresses() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _g = rt.enter();
    let make = |me: &str, login: &str, cb: &str| {
        Sso::new(Config {
            pool: PgPoolOptions::new()
                .connect_lazy("postgres://x@127.0.0.1/x")
                .unwrap(),
            avatars: None,
            me_url: me.into(),
            me_id: "/id".into(),
            cookie: "lms_session".into(),
            login_url: login.into(),
            callback: cb.into(),
            mode: Mode::All,
        })
        .is_ok()
    };
    let (me, l) = ("http://127.0.0.1:8080/api/v1/me", "https://lms.test/login");
    assert!(make(me, l, CALLBACK));
    assert!(make(me, "https://lms.test/login?from=community", CALLBACK));
    assert!(!make("http://10.0.0.1/me", l, CALLBACK));
    assert!(!make("http://127.0.0.1.evil.test/me", l, CALLBACK));
    assert!(!make(me, "javascript:alert(1)", CALLBACK));
    assert!(!make(me, "https://a\"><script>", CALLBACK));
    assert!(!make(me, l, "http://c.test/auth/callback"));
}
