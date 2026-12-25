#![allow(clippy::unwrap_used)]
//! Ảnh đại diện dùng chung và số chưa đọc: cầu ↔ LMS giả (HTTP thật) ↔ database Community thật với đúng role `community_avatar`.
use std::collections::HashSet;

use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    http::{HeaderMap, Request, StatusCode, header},
    routing::get,
};
use community_sso::{Config, Mode, Sso, router};
use lms_contract::LmsIdentity;
use serde_json::{Value, json};
use services::{avatar, community::sync_user};
use sqlx::{Executor, PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;
use uuid::Uuid;

struct T {
    /// Superuser trong database Community.
    admin: PgPool,
    hp: String,
    db: String,
    /// LMS giả: cookie `lms_session=<uuid>` là phiên của đúng người đó.
    me: String,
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
        eprintln!("SKIPPED avatar tests: env not set");
        return None;
    };
    let db = format!("av_{}", Uuid::now_v7().simple());
    PgPool::connect(&admin)
        .await
        .unwrap()
        .execute(format!("CREATE DATABASE {db} OWNER community_owner").as_str())
        .await
        .unwrap();
    let pool = |role: &str| {
        PgPoolOptions::new()
            .max_connections(4)
            .connect_lazy(&format!("postgres://{role}@{hp}/{db}"))
            .unwrap()
    };
    let owner = pool("community_owner");
    sqlx::migrate!("../../migrations")
        .run(&owner)
        .await
        .unwrap();
    owner
        .execute(include_str!("../../../deploy/db/grants.sql"))
        .await
        .unwrap();
    let me = serve(Router::new().route(
        "/me",
        get(async |h: HeaderMap| {
            let c = h[header::COOKIE].to_str().unwrap();
            match c.strip_prefix("lms_session=").unwrap().parse::<Uuid>() {
                Ok(id) => format!(r#"{{"user":{{"profile":{{"id":"{id}"}}}}}}"#),
                Err(_) => r#"{"user":null}"#.into(),
            }
        }),
    ))
    .await;
    Some(T {
        admin: pool("postgres"),
        hp,
        db,
        me,
    })
}

async fn serve(app: Router) -> String {
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(l, app).await });
    format!("http://{addr}/me")
}

impl T {
    fn pool(&self, role: &str) -> PgPool {
        PgPoolOptions::new()
            .max_connections(4)
            .acquire_timeout(std::time::Duration::from_secs(3))
            .connect_lazy(&format!("postgres://{role}@{}/{}", self.hp, self.db))
            .unwrap()
    }
    /// Kết nối của API Community.
    fn community(&self) -> store::Db {
        store::Db::new(self.pool("community_app"))
    }
    fn app(&self, mode: Mode) -> Router {
        self.app_with(mode, &self.me, Some(self.pool("community_avatar")))
    }
    fn app_with(&self, mode: Mode, me: &str, avatars: Option<PgPool>) -> Router {
        router(
            Sso::new(Config {
                pool: self.pool("community_avatar"), // không dùng tới ở đây
                avatars,
                me_url: me.into(),
                me_id: "/user/profile/id".into(),
                cookie: "lms_session".into(),
                login_url: "https://lms.test/login?from=community".into(),
                callback: "https://c.test/auth/callback".into(),
                mode,
            })
            .unwrap(),
        )
    }
    /// Lần đăng nhập Community của người này (cùng hàm mà `/auth/callback` gọi).
    async fn enters(&self, lms_id: Uuid) -> Uuid {
        sync_user(
            &self.community(),
            &LmsIdentity {
                lms_user_id: lms_id,
                display_name: "Học viên Thử".into(),
                role: "learner".into(),
                is_active: true,
                organization: None,
                enrollments: vec![],
            },
        )
        .await
        .unwrap()
        .user_id
    }
    /// Ảnh mà Community hiện cho chính người đó.
    async fn shown(&self, user: Uuid) -> Option<i16> {
        avatar::of_users(&self.community(), user, &[user])
            .await
            .unwrap()
            .first()
            .map(|a| a.avatar)
    }
    async fn waiting(&self) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM lms_avatars")
            .fetch_one(&self.admin)
            .await
            .unwrap()
    }
}

const SAME: (&str, &str) = ("sec-fetch-site", "same-origin");
const JSON: (&str, &str) = ("content-type", "application/json");

async fn send(
    app: &Router,
    method: &str,
    uri: &str,
    user: Option<Uuid>,
    headers: &[(&str, &str)],
    body: &str,
) -> (StatusCode, HeaderMap, Bytes) {
    let mut r = Request::builder().method(method).uri(uri);
    if let Some(u) = user {
        r = r.header(header::COOKIE, format!("a=1; lms_session={u}"));
    }
    for (k, v) in headers {
        r = r.header(*k, *v);
    }
    let r = app
        .clone()
        .oneshot(r.body(Body::from(body.to_string())).unwrap())
        .await
        .unwrap();
    let (p, b) = r.into_parts();
    (p.status, p.headers, to_bytes(b, 1 << 20).await.unwrap())
}

/// Mọi câu trả lời của `/sso/avatar` đều là JSON, không lưu đệm, không chuyển hướng.
async fn call(
    app: &Router,
    method: &str,
    user: Option<Uuid>,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, Value) {
    let (st, h, b) = send(app, method, "/sso/avatar", user, headers, body).await;
    assert_eq!(h[header::CACHE_CONTROL], "no-store");
    assert_eq!(h[header::CONTENT_TYPE], "application/json");
    assert!(!h.contains_key(header::LOCATION));
    let v: Value = serde_json::from_slice(&b).unwrap();
    assert_eq!(st.is_success(), v.get("avatar").is_some(), "{st} {v}");
    assert_eq!(st.is_success(), v.get("code").is_none(), "{st} {v}");
    (st.as_u16(), v)
}
async fn read(app: &Router, user: Uuid) -> (u16, Value) {
    call(app, "GET", Some(user), &[SAME], "").await
}
async fn choose(app: &Router, user: Uuid, n: impl Into<Value>) -> (u16, Value) {
    let body = json!({"avatar": n.into()}).to_string();
    call(app, "PUT", Some(user), &[SAME, JSON], &body).await
}
fn is(n: impl Into<Value>) -> (u16, Value) {
    (200, json!({"avatar": n.into()}))
}

#[tokio::test]
async fn both_sides_share_one_choice() {
    let Some(t) = start().await else { return };
    let (app, lms_id) = (t.app(Mode::All), Uuid::now_v7());
    let user = t.enters(lms_id).await;
    assert_eq!(read(&app, lms_id).await, is(Value::Null));
    // Đổi ở LMS, Community thấy.
    assert_eq!(choose(&app, lms_id, 12).await, is(12));
    assert_eq!(t.shown(user).await, Some(12));
    // Đổi ở Community, LMS thấy.
    avatar::set(&t.community(), user, Some(24)).await.unwrap();
    assert_eq!(read(&app, lms_id).await, is(24));
    // Bỏ ảnh ở LMS.
    assert_eq!(choose(&app, lms_id, Value::Null).await, is(Value::Null));
    assert_eq!(t.shown(user).await, None);
    assert_eq!(read(&app, lms_id).await, is(Value::Null));
    assert_eq!(
        t.waiting().await,
        0,
        "người đã có tài khoản không qua bảng tạm"
    );
}

#[tokio::test]
async fn someone_new_to_community_keeps_the_choice_made_in_lms() {
    let Some(t) = start().await else { return };
    let app = t.app(Mode::All);
    let (a, b, c) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    for n in [3, 7] {
        assert_eq!(choose(&app, a, n).await, is(n));
        assert_eq!(read(&app, a).await, is(n));
    }
    assert_eq!(choose(&app, b, 5).await, is(5));
    assert_eq!(choose(&app, b, Value::Null).await, is(Value::Null));
    assert_eq!(read(&app, b).await, is(Value::Null));
    assert_eq!(t.waiting().await, 1);

    let (ua, ub, uc) = (t.enters(a).await, t.enters(b).await, t.enters(c).await);
    assert_eq!(t.shown(ua).await, Some(7), "đúng ảnh ngay lần đầu");
    assert_eq!((t.shown(ub).await, t.shown(uc).await), (None, None));
    assert_eq!(
        t.waiting().await,
        0,
        "chuyển hẳn sang tài khoản, không giữ hai nơi"
    );
    assert_eq!(read(&app, a).await, is(7));

    // Đăng nhập lại và đồng bộ định kỳ không kéo ảnh cũ về.
    avatar::set(&t.community(), ua, Some(9)).await.unwrap();
    assert_eq!(t.enters(a).await, ua);
    assert_eq!(t.shown(ua).await, Some(9));
    assert_eq!(read(&app, a).await, is(9));
}

/// Đổi ảnh đúng lúc tài khoản đang được tạo: không bao giờ kẹt ở bảng tạm, không bao giờ mất.
#[tokio::test]
async fn choosing_while_the_account_is_being_created_is_never_lost() {
    let Some(t) = start().await else { return };
    let app = t.app(Mode::All);
    for i in 0..40 {
        let id = Uuid::now_v7();
        let n = i % 24 + 1;
        let (r, user) = tokio::join!(choose(&app, id, n), t.enters(id));
        assert_eq!(r, is(n));
        assert_eq!(t.shown(user).await, Some(n));
    }
    // Ép đúng thứ tự khó: tài khoản đã chèn nhưng chưa commit thì lệnh đổi ảnh phải chờ.
    let id = Uuid::now_v7();
    let mut tx = t.admin.begin().await.unwrap();
    sqlx::query(
        "INSERT INTO users(id,lms_user_id,display_name,role_cache) VALUES ($1,$1,'X','learner')",
    )
    .bind(id)
    .execute(&mut *tx)
    .await
    .unwrap();
    let put = tokio::spawn({
        let app = app.clone();
        async move { choose(&app, id, 4).await }
    });
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    assert!(!put.is_finished());
    tx.commit().await.unwrap();
    assert_eq!(put.await.unwrap(), is(4));
    assert_eq!((t.shown(id).await, t.waiting().await), (Some(4), 0));
}

#[tokio::test]
async fn bad_values_strangers_and_other_sites_are_refused() {
    let Some(t) = start().await else { return };
    let (app, id) = (t.app(Mode::All), Uuid::now_v7());
    assert_eq!(choose(&app, id, 2).await, is(2));
    for body in [
        r#"{"avatar":0}"#,
        r#"{"avatar":25}"#,
        r#"{"avatar":-1}"#,
        r#"{"avatar":99999999}"#,
        r#"{"avatar":1.5}"#,
        r#"{"avatar":"abc"}"#,
        r#"{"avatar":"3"}"#,
        "{}",
        "",
        "[]",
        "null",
        // Không nhận id người dùng từ trình duyệt.
        r#"{"avatar":3,"user_id":"00000000-0000-0000-0000-000000000000"}"#,
    ] {
        let r = call(&app, "PUT", Some(id), &[SAME, JSON], body).await;
        assert_eq!(r.0, 400, "{body}");
    }
    let long = format!(r#"{{"avatar":3{}}}"#, " ".repeat(2000));
    assert_eq!(
        call(&app, "PUT", Some(id), &[SAME, JSON], &long).await.0,
        400
    );
    let ok = r#"{"avatar":3}"#;
    for (headers, want) in [
        (&[JSON][..], 403),
        (&[JSON, ("sec-fetch-site", "cross-site")], 403),
        (&[JSON, ("sec-fetch-site", "same-site")], 403),
        (&[JSON, ("sec-fetch-site", "none")], 403),
        (&[SAME], 400),
        (&[SAME, ("content-type", "text/plain")], 400),
        (
            &[SAME, ("content-type", "application/x-www-form-urlencoded")],
            400,
        ),
    ] {
        assert_eq!(
            call(&app, "PUT", Some(id), headers, ok).await.0,
            want,
            "{headers:?}"
        );
    }
    for site in ["cross-site", "same-site"] {
        let r = call(&app, "GET", Some(id), &[("sec-fetch-site", site)], "").await;
        assert_eq!(r.0, 403, "{site}");
    }
    // Không cookie, hoặc phiên LMS không còn hiệu lực.
    assert_eq!(call(&app, "GET", None, &[SAME], "").await.0, 401);
    assert_eq!(call(&app, "PUT", None, &[SAME, JSON], ok).await.0, 401);
    let (st, _, _) = send(
        &app,
        "GET",
        "/sso/avatar",
        None,
        &[("cookie", "lms_session=sai")],
        "",
    )
    .await;
    assert_eq!(st, StatusCode::UNAUTHORIZED);
    assert_eq!(
        read(&app, id).await,
        is(2),
        "không lần nào ở trên đổi được ảnh"
    );
    let utf8 = ("content-type", "application/json; charset=utf-8");
    assert_eq!(call(&app, "PUT", Some(id), &[SAME, utf8], ok).await, is(3));
}

#[tokio::test]
async fn sso_mode_and_locked_accounts() {
    let Some(t) = start().await else { return };
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let pilot = t.app(Mode::Pilot(HashSet::from([a])));
    assert_eq!(choose(&pilot, a, 1).await, is(1));
    assert_eq!(choose(&pilot, b, 1).await.0, 403);
    assert_eq!(read(&pilot, b).await.0, 403);
    let off = t.app(Mode::Off);
    assert_eq!(
        (read(&off, a).await.0, choose(&off, a, 2).await.0),
        (403, 403)
    );

    let app = t.app(Mode::All);
    let user = t.enters(a).await;
    for status in ["lms_disabled", "deleted"] {
        sqlx::query("UPDATE users SET status = $1")
            .bind(status)
            .execute(&t.admin)
            .await
            .unwrap();
        assert_eq!(
            (read(&app, a).await.0, choose(&app, a, 2).await.0),
            (403, 403)
        );
    }
    let kept: i16 = sqlx::query_scalar("SELECT avatar FROM users WHERE id = $1")
        .bind(user)
        .fetch_one(&t.admin)
        .await
        .unwrap();
    assert_eq!((kept, t.waiting().await), (1, 0));
    let refusing = serve(Router::new().route("/me", get(async || StatusCode::FORBIDDEN))).await;
    let app = t.app_with(Mode::All, &refusing, Some(t.pool("community_avatar")));
    assert_eq!(read(&app, b).await.0, 403);
}

#[tokio::test]
async fn trouble_is_503_and_too_many_calls_is_429() {
    let Some(t) = start().await else { return };
    let (a, b) = (Uuid::now_v7(), Uuid::now_v7());
    let db = || Some(t.pool("community_avatar"));
    let broken = serve(Router::new().route("/me", get(async || StatusCode::INTERNAL_SERVER_ERROR)));
    let dead = PgPoolOptions::new()
        .acquire_timeout(std::time::Duration::from_millis(300))
        .connect_lazy("postgres://x@127.0.0.1:1/x")
        .unwrap();
    for app in [
        t.app_with(Mode::All, "http://127.0.0.1:1/me", db()),
        t.app_with(Mode::All, &broken.await, db()),
        t.app_with(Mode::All, &t.me, None),
        t.app_with(Mode::All, &t.me, Some(dead)),
    ] {
        assert_eq!(
            (read(&app, a).await.0, choose(&app, a, 2).await.0),
            (503, 503)
        );
    }
    let app = t.app(Mode::All);
    for n in 1..=20 {
        assert_eq!(choose(&app, a, n).await, is(n));
    }
    let (st, h, _) = send(
        &app,
        "PUT",
        "/sso/avatar",
        Some(a),
        &[SAME, JSON],
        r#"{"avatar":1}"#,
    )
    .await;
    assert_eq!(
        (st.as_u16(), &h[header::RETRY_AFTER]),
        (429, &"60".parse().unwrap())
    );
    assert_eq!(read(&app, a).await, is(20), "hết lượt đổi vẫn xem được");
    assert_eq!(
        choose(&app, b, 1).await,
        is(1),
        "người khác không bị ảnh hưởng"
    );
}

#[tokio::test]
async fn all_24_images_have_the_same_numbers_as_in_community() {
    let Some(t) = start().await else { return };
    // Community tắt hay LMS hỏng thì ảnh vẫn mở được; không cần đăng nhập.
    let app = t.app_with(Mode::Off, "http://127.0.0.1:1/me", None);
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/../../web/src/assets/avatars");
    assert_eq!(std::fs::read_dir(dir).unwrap().count(), 24);
    let mut seen = HashSet::new();
    for n in 1..=24 {
        let (st, h, b) = send(
            &app,
            "GET",
            &format!("/sso/avatars/{n}.webp"),
            None,
            &[],
            "",
        )
        .await;
        assert_eq!(st, StatusCode::OK, "{n}");
        assert_eq!(h[header::CONTENT_TYPE], "image/webp");
        assert_eq!(h[header::CACHE_CONTROL], "public, max-age=86400");
        assert_eq!(
            b,
            std::fs::read(format!("{dir}/avatar-{n:02}.webp")).unwrap(),
            "{n}"
        );
        assert!(seen.insert(b), "ảnh {n} trùng ảnh khác");
    }
    for bad in [
        "0.webp",
        "25.webp",
        "01.webp",
        "+1.webp",
        "1.png",
        "1",
        "..%2f1.webp",
    ] {
        let (st, _, _) = send(&app, "GET", &format!("/sso/avatars/{bad}"), None, &[], "").await;
        assert_eq!(st, StatusCode::NOT_FOUND, "{bad}");
    }
}

#[tokio::test]
async fn avatar_role_can_only_call_its_three_functions() {
    let Some(t) = start().await else { return };
    let p = t.pool("community_avatar");
    for q in [
        "SELECT * FROM users",
        "UPDATE users SET avatar = 1",
        "SELECT * FROM lms_avatars",
        "SELECT * FROM sessions",
        "SELECT * FROM posts",
        "SELECT lms_avatar_lock(gen_random_uuid())",
        "CREATE TABLE x(i int)",
    ] {
        let e = p.execute(q).await.unwrap_err().to_string();
        assert!(e.contains("permission denied"), "{q}: {e}");
    }
    for q in [
        "SELECT * FROM lms_avatar_get(gen_random_uuid())",
        "SELECT lms_avatar_set(gen_random_uuid(), 1::smallint)",
        "SELECT lms_unread(gen_random_uuid())",
        "SELECT * FROM lms_avatars",
    ] {
        let e = t.pool("community_app").execute(q).await.unwrap_err();
        assert!(e.to_string().contains("permission denied"), "{q}: {e}");
    }
}

/// `/sso/unread`: luôn là JSON, không lưu đệm, không chuyển hướng.
async fn unread(app: &Router, user: Option<Uuid>, headers: &[(&str, &str)]) -> (u16, Value) {
    let (st, h, b) = send(app, "GET", "/sso/unread", user, headers, "").await;
    assert_eq!(h[header::CACHE_CONTROL], "no-store");
    assert_eq!(h[header::CONTENT_TYPE], "application/json");
    assert!(!h.contains_key(header::LOCATION));
    let v: Value = serde_json::from_slice(&b).unwrap();
    if st.is_success() {
        assert_eq!(v.as_object().unwrap().len(), 1, "chỉ một con số: {v}");
        return (st.as_u16(), v["unread"].clone());
    }
    assert!(v["code"].is_string(), "{v}");
    (st.as_u16(), Value::Null)
}

#[tokio::test]
async fn unread_is_one_number_for_the_signed_in_person_and_writes_nothing() {
    let Some(t) = start().await else { return };
    let app = t.app(Mode::All);
    let (a, b, stranger) = (Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7());
    let (ua, ub) = (t.enters(a).await, t.enters(b).await);
    // Cộng đồng chung có sẵn; a có 2 thông báo và 1 tin nhắn mới, b là người gửi tin.
    let c: Uuid = sqlx::query_scalar("SELECT community_id FROM memberships WHERE user_id = $1")
        .bind(ua)
        .fetch_one(&t.admin)
        .await
        .unwrap();
    sqlx::query("INSERT INTO notifications(user_id, community_id, type, object_kind, object_id) SELECT $1, $2, 'moderated_hide', 'question', gen_random_uuid() FROM generate_series(1,2)")
        .bind(ua).bind(c).execute(&t.admin).await.unwrap();
    let db = t.community();
    let ch = services::chat::list_channels(&db, ub, c).await.unwrap()[0].id;
    services::chat::create_topic(&db, ub, ch, "Lịch học", "Chào cả lớp", None)
        .await
        .unwrap();
    // Đếm mọi dòng của các bảng có thể bị ghi.
    let rows = async || -> Vec<Option<String>> {
        sqlx::query_scalar("SELECT md5(string_agg(x, '|' ORDER BY x)) FROM (
              SELECT 'u' AS k, to_jsonb(u)::text AS x FROM users u UNION ALL SELECT 's', to_jsonb(s)::text FROM sessions s
              UNION ALL SELECT 'n', to_jsonb(n)::text FROM notifications n UNION ALL SELECT 'c', to_jsonb(r)::text FROM chat_read_cursors r) z GROUP BY k ORDER BY k")
            .fetch_all(&t.admin).await.unwrap()
    };
    let before = rows().await;
    assert_eq!(unread(&app, Some(a), &[SAME]).await, (200, json!(3)));
    assert_eq!(unread(&app, Some(b), &[]).await, (200, json!(0)));
    assert_eq!(unread(&app, Some(stranger), &[SAME]).await, (200, json!(0)));
    assert_eq!(rows().await, before, "chỉ hỏi thì không ghi gì");
    assert_eq!(unread(&app, None, &[SAME]).await.0, 401);
    let cross = [("sec-fetch-site", "cross-site")];
    assert_eq!(unread(&app, Some(a), &cross).await.0, 403);

    // Chưa mở, ngoài nhóm thử, tài khoản Community bị khóa: 0.
    let pilot = t.app(Mode::Pilot(HashSet::from([b])));
    for app in [&pilot, &t.app(Mode::Off)] {
        assert_eq!(unread(app, Some(a), &[SAME]).await, (200, json!(0)));
    }
    sqlx::query("UPDATE users SET status = 'lms_disabled'")
        .execute(&t.admin)
        .await
        .unwrap();
    assert_eq!(unread(&app, Some(a), &[SAME]).await, (200, json!(0)));
}

#[tokio::test]
async fn unread_trouble_is_503_within_about_a_second() {
    let Some(t) = start().await else { return };
    let a = Uuid::now_v7();
    let db = || Some(t.pool("community_avatar"));
    let slow = serve(Router::new().route(
        "/me",
        get(async || tokio::time::sleep(std::time::Duration::from_secs(4)).await),
    ))
    .await;
    let broken =
        serve(Router::new().route("/me", get(async || StatusCode::INTERNAL_SERVER_ERROR))).await;
    for app in [
        t.app_with(Mode::All, &slow, db()),
        t.app_with(Mode::All, &broken, db()),
        t.app_with(Mode::All, "http://127.0.0.1:1/me", db()),
        t.app_with(Mode::All, &t.me, None),
    ] {
        let at = std::time::Instant::now();
        assert_eq!(unread(&app, Some(a), &[SAME]).await.0, 503);
        assert!(at.elapsed().as_millis() < 1500, "{:?}", at.elapsed());
    }
    // Hỏi nhiều thì 429, nhưng không ăn vào lượt của ảnh đại diện.
    let app = t.app(Mode::All);
    for _ in 0..120 {
        assert_eq!(unread(&app, Some(a), &[SAME]).await.0, 200);
    }
    assert_eq!(unread(&app, Some(a), &[SAME]).await.0, 429);
    assert_eq!(read(&app, a).await, is(Value::Null));
}
