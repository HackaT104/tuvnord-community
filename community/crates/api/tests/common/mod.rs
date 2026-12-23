#![allow(clippy::unwrap_used, clippy::expect_used, dead_code)]
//! Test HTTP + DB thật (TEST_ADMIN_URL, TEST_HOST_PORT như crate store). Không đặt biến ⇒ bỏ qua có cảnh báo.
use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use community_api::{
    AppState,
    lms::{LmsIdentity, pkce_challenge},
    router,
};
use http_body_util::BodyExt;
use sqlx::{Executor, PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;
use uuid::Uuid;

mod mock_lms;
pub use mock_lms::MockLms;

pub const ORIGIN: &str = "https://community.test";

pub struct Env {
    pub app: Router,
    pub state: AppState,
    pub lms: Arc<MockLms>,
    pub seeder: PgPool,
    pub db: store::Db,
    /// Pool của worker (role community_worker, BYPASSRLS).
    pub worker: PgPool,
    /// Pool tìm kiếm (5 kết nối, chờ tối đa 300 ms) để test quá tải.
    pub search: PgPool,
    /// Cổng giới hạn đồng thời tìm kiếm (8 chỗ).
    pub gate: std::sync::Arc<tokio::sync::Semaphore>,
}

pub async fn setup() -> Option<Env> {
    setup_with(Default::default()).await
}

pub async fn setup_with(limits: community_api::Limits) -> Option<Env> {
    setup_rt(limits, Default::default()).await
}

pub async fn setup_rt(limits: community_api::Limits, rt: realtime::Config) -> Option<Env> {
    let admin = std::env::var("TEST_ADMIN_URL").ok()?;
    let hp = std::env::var("TEST_HOST_PORT").ok()?;
    let ap = PgPoolOptions::new()
        .max_connections(1)
        .connect(&admin)
        .await
        .unwrap();
    let name = format!("api_{}", Uuid::now_v7().simple());
    ap.execute(format!("CREATE DATABASE {name} OWNER community_owner").as_str())
        .await
        .unwrap();
    let owner = PgPoolOptions::new()
        .max_connections(1)
        .connect(&format!("postgres://community_owner@{hp}/{name}"))
        .await
        .unwrap();
    sqlx::migrate!("../../migrations")
        .run(&owner)
        .await
        .unwrap();
    owner
        .execute(include_str!("../../../../deploy/db/grants.sql"))
        .await
        .unwrap();
    let seeder = PgPoolOptions::new()
        .max_connections(2)
        .connect(&format!("postgres://postgres@{hp}/{name}"))
        .await
        .unwrap();
    let pool = PgPoolOptions::new()
        .max_connections(5)
        .connect(&format!("postgres://community_app@{hp}/{name}"))
        .await
        .unwrap();
    let search_pool = PgPoolOptions::new()
        .max_connections(5)
        .acquire_timeout(std::time::Duration::from_millis(300))
        .connect(&format!("postgres://community_search@{hp}/{name}"))
        .await
        .unwrap();
    let worker = PgPoolOptions::new()
        .max_connections(4)
        .connect(&format!("postgres://community_worker@{hp}/{name}"))
        .await
        .unwrap();
    store::Db::new(worker.clone())
        .assert_role_safe(true)
        .await
        .unwrap();
    let db = store::Db::new(pool).with_search_pool(search_pool.clone());
    db.assert_role_safe(false).await.unwrap();
    db.assert_search_role_safe().await.unwrap();
    let lms = Arc::new(MockLms::new(b"test-key"));
    let gate = std::sync::Arc::new(tokio::sync::Semaphore::new(8));
    let hub = community_api::ws::ChatHub::new(rt);
    let state = AppState {
        db: db.clone(),
        lms: lms.clone(),
        lms_authorize_url: "https://lms.test/sso/authorize".into(),
        allowed_origin: ORIGIN.into(),
        secure_cookies: true,
        trust_proxy: false,
        limits,
        search_gate: gate.clone(),
        hub: hub.clone(),
        uploads: community_api::attachments::Uploads::disabled(),
        ws_pending: community_api::ratelimit::PerKey::new(200),
        metrics: Default::default(),
    };
    Some(Env {
        app: router(state.clone()),
        state,
        lms,
        seeder,
        db,
        worker,
        search: search_pool,
        gate,
    })
}

pub fn ident(active: bool) -> LmsIdentity {
    LmsIdentity {
        lms_user_id: Uuid::now_v7(),
        display_name: "Học viên Thử".into(),
        role: "learner".into(),
        is_active: active,
        organization: None,
        enrollments: vec![],
    }
}

pub async fn send(app: &Router, req: Request<Body>) -> (StatusCode, axum::http::HeaderMap, String) {
    let r = app.clone().oneshot(req).await.unwrap();
    let (st, h) = (r.status(), r.headers().clone());
    let b = r.into_body().collect().await.unwrap().to_bytes();
    (st, h, String::from_utf8_lossy(&b).into_owned())
}
pub fn get(uri: &str, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::builder().uri(uri);
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    b.body(Body::empty()).unwrap()
}
pub fn cookies(h: &axum::http::HeaderMap) -> Vec<String> {
    h.get_all(header::SET_COOKIE)
        .iter()
        .map(|v| v.to_str().unwrap().to_string())
        .collect()
}
pub fn pair(set_cookie: &str) -> String {
    set_cookie.split(';').next().unwrap().to_string()
}

/// Bắt đầu luồng: trả (cookie state, state, challenge, verifier).
pub async fn begin(app: &Router) -> (String, String, String, String) {
    let (st, h, _) = send(app, get("/auth/login", None)).await;
    assert!(st.is_redirection());
    let loc = h
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(loc.starts_with("https://lms.test/sso/authorize?state="));
    let sc = cookies(&h)
        .into_iter()
        .find(|c| c.starts_with("__Host-sso_state="))
        .unwrap();
    assert!(sc.contains("HttpOnly") && sc.contains("Secure") && sc.contains("SameSite=Lax"));
    let cookie = pair(&sc);
    let (state, verifier) = cookie
        .trim_start_matches("__Host-sso_state=")
        .split_once('.')
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .unwrap();
    let challenge = loc.split("challenge=").nth(1).unwrap().to_string();
    assert_eq!(challenge, pkce_challenge(&verifier));
    (cookie, state, challenge, verifier)
}

pub async fn login_ok(e: &Env, id: LmsIdentity) -> String {
    let (cookie, state, challenge, _) = begin(&e.app).await;
    let code = e.lms.issue_code(id, &challenge);
    let (st, h, _) = send(
        &e.app,
        get(
            &format!("/auth/callback?code={code}&state={state}"),
            Some(&cookie),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::FOUND);
    pair(
        &cookies(&h)
            .into_iter()
            .find(|c| c.starts_with("__Host-community_session="))
            .expect("session cookie"),
    )
}

pub struct Person {
    pub cookie: String,
    pub id: Uuid,
}

pub async fn community(db: &PgPool, slug: &str) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO communities(id,kind,lms_ref,slug,name) VALUES ($1,'course',$2,$2,$2)")
        .bind(id)
        .bind(slug)
        .execute(db)
        .await
        .unwrap();
    id
}

/// Đăng nhập qua SSO mock rồi cấp membership (role, access) theo danh sách.
pub async fn person(e: &Env, name: &str, memberships: &[(Uuid, &str, &str)]) -> Person {
    let mut id = ident(true);
    id.display_name = name.into();
    let lms_id = id.lms_user_id;
    let cookie = login_ok(e, id).await;
    let uid: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE lms_user_id=$1")
        .bind(lms_id)
        .fetch_one(&e.seeder)
        .await
        .unwrap();
    for (c, role, access) in memberships {
        sqlx::query("INSERT INTO memberships(community_id,user_id,role,source,access) VALUES ($1,$2,$3,'manual',$4)")
            .bind(c)
            .bind(uid)
            .bind(role)
            .bind(access)
            .execute(&e.seeder)
            .await
            .unwrap();
    }
    Person { cookie, id: uid }
}

pub fn post(
    uri: &str,
    cookie: Option<&str>,
    idem: Option<&str>,
    body: serde_json::Value,
    origin: Option<&str>,
) -> Request<Body> {
    let mut b = Request::builder()
        .method("POST")
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json");
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    if let Some(k) = idem {
        b = b.header("idempotency-key", k);
    }
    if let Some(o) = origin {
        b = b.header("origin", o);
    }
    b.body(Body::from(body.to_string())).unwrap()
}

pub async fn ask(
    app: &Router,
    p: &Person,
    c: Uuid,
    title: &str,
    body: &str,
    idem: Option<&str>,
) -> (StatusCode, axum::http::HeaderMap, String) {
    send(
        app,
        post(
            &format!("/api/communities/{c}/questions"),
            Some(&p.cookie),
            idem,
            serde_json::json!({"title": title, "body_md": body}),
            Some(ORIGIN),
        ),
    )
    .await
}

pub fn id_of(body: &str) -> Uuid {
    serde_json::from_str::<serde_json::Value>(body).unwrap()["id"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

/// Chạy worker thông báo cho tới khi outbox hết sự kiện chưa xử lý.
pub async fn drain(e: &Env) {
    for _ in 0..20 {
        services::notify::process_batch(&e.worker, 100)
            .await
            .unwrap();
        let left: i64 = sqlx::query_scalar(
            "SELECT count(*) FROM outbox WHERE processed_at IS NULL AND attempts < 10",
        )
        .fetch_one(&e.seeder)
        .await
        .unwrap();
        if left == 0 {
            return;
        }
    }
    panic!("outbox không cạn");
}
