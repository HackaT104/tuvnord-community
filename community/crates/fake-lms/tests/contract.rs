#![allow(clippy::unwrap_used)]
//! Bản đọc database LMS ↔ LMS giả trên PostgreSQL thật, với role và view đúng như deploy/lms/community_export.sql.
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
    response::Response,
};
use fake_lms::{FakeLms, init, router};
use lms_contract::{LmsClient, LmsError, db::DbLms, pkce_challenge};
use sqlx::{Executor, PgPool, postgres::PgPoolOptions};
use tower::ServiceExt;
use uuid::Uuid;

const VERIFIER: &str = "verifier-verifier-verifier";
const STATE: &str = "state-state-state-state";

/// `community_reader` chỉ được 4 kết nối trên cả cluster (đúng như ở LMS thật) nên các test phải chạy lần lượt.
static ONE_AT_A_TIME: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

struct T {
    _turn: tokio::sync::MutexGuard<'static, ()>,
    app: Router,
    admin: PgPool,
    url: String,
    lms: DbLms,
    accounts: Vec<(String, String)>,
}

impl T {
    async fn sql(&self, q: &str) {
        self.admin.execute(q).await.unwrap();
    }
    async fn id(&self, login: &str) -> Uuid {
        sqlx::query_scalar("SELECT id FROM fake_lms.accounts WHERE login = $1")
            .bind(login)
            .fetch_one(&self.admin)
            .await
            .unwrap()
    }
    fn password(&self, login: &str) -> &str {
        &self.accounts.iter().find(|a| a.0 == login).unwrap().1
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
        let r = self.login("hocvien1", self.password("hocvien1")).await;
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

async fn start() -> Option<T> {
    let (Ok(admin), Ok(hp)) = (
        std::env::var("TEST_ADMIN_URL"),
        std::env::var("TEST_HOST_PORT"),
    ) else {
        eprintln!("SKIPPED fake-lms tests: env not set");
        return None;
    };
    let turn = ONE_AT_A_TIME.lock().await;
    let name = format!("api_{}", Uuid::now_v7().simple());
    PgPool::connect(&admin)
        .await
        .unwrap()
        .execute(format!("CREATE DATABASE {name}").as_str())
        .await
        .unwrap();
    let admin = PgPoolOptions::new()
        .max_connections(3)
        .connect(&format!("postgres://postgres@{hp}/{name}"))
        .await
        .unwrap();
    let accounts = init(&admin, 2).await.unwrap();
    let url = format!("postgres://community_reader@{hp}/{name}");
    Some(T {
        _turn: turn,
        app: router(FakeLms::new(admin.clone(), "https://c.test/auth/callback").unwrap()),
        lms: DbLms::new(&url).unwrap(),
        admin,
        url,
        accounts,
    })
}

#[tokio::test]
async fn login_then_exchange() {
    let Some(t) = start().await else { return };
    let code = t.code().await;
    assert_eq!(
        t.lms.exchange(&code, "khac").await,
        Err(LmsError::InvalidCode)
    );
    assert_eq!(
        t.lms.exchange("khong-co", VERIFIER).await,
        Err(LmsError::InvalidCode)
    );
    let id = t.lms.exchange(&code, VERIFIER).await.unwrap();
    assert_eq!(
        (id.lms_user_id, id.display_name.as_str(), id.role.as_str()),
        (t.id("hocvien1").await, "Học viên Thử 1", "learner")
    );
    assert_eq!(id.enrollments.len(), 2);
    let raw: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM community_export.sso_codes WHERE code_hash = convert_to($1, 'UTF8')",
    )
    .bind(&code)
    .fetch_one(&t.admin)
    .await
    .unwrap_or(0);
    assert_eq!(raw, 0, "LMS không lưu mã thô");
    // Hết hạn, hoặc LMS đặt hạn quá dài.
    for exp in ["now() - interval '1 second'", "now() + interval '1 day'"] {
        t.sql(&format!(
            "UPDATE community_export.sso_codes SET expires_at = {exp}"
        ))
        .await;
        assert_eq!(
            t.lms.exchange(&code, VERIFIER).await,
            Err(LmsError::InvalidCode),
            "{exp}"
        );
    }
}

#[tokio::test]
async fn introspect_reads_current_state() {
    let Some(t) = start().await else { return };
    let id = t.id("quanly").await;
    let me = t.lms.introspect(id).await.unwrap();
    assert!(me.is_active);
    assert_eq!(me.organization.unwrap().name, "Công ty Thử Nghiệm");
    t.sql("UPDATE fake_lms.accounts SET is_active = false, full_name = NULL, organization_id = NULL WHERE login = 'quanly'").await;
    let me = t.lms.introspect(id).await.unwrap();
    assert!(!me.is_active && me.organization.is_none());
    assert_eq!(me.display_name, "Người dùng");
    assert_eq!(
        t.lms.introspect(Uuid::now_v7()).await,
        Err(LmsError::NotFound)
    );
    // Không ghi danh khóa nào là chuyện bình thường khi người khác vẫn có.
    assert!(
        t.lms
            .introspect(t.id("quantri").await)
            .await
            .unwrap()
            .enrollments
            .is_empty()
    );
}

/// Mỗi sự cố ở LMS phải khác hẳn "không có người này" và "không còn ghi danh".
#[tokio::test]
async fn incidents_never_look_like_lost_access() {
    let Some(t) = start().await else { return };
    let id = t.id("hocvien1").await;
    let get = || t.lms.introspect(id);
    assert!(get().await.is_ok());
    for (breaks, fixes, want) in [
        (
            "REVOKE USAGE ON SCHEMA community_export FROM community_reader",
            "GRANT USAGE ON SCHEMA community_export TO community_reader",
            LmsError::Unavailable,
        ),
        (
            "ALTER VIEW community_export.users RENAME TO x",
            "ALTER VIEW community_export.x RENAME TO users",
            LmsError::Unavailable,
        ),
        // View bị lọc hết dòng (RLS, khôi phục dở).
        (
            "ALTER TABLE fake_lms.enrollments RENAME TO e_old; CREATE OR REPLACE VIEW community_export.enrollments AS SELECT account_id AS lms_user_id, course_id, course_id AS course_name, role, active FROM fake_lms.e_old WHERE false",
            "CREATE OR REPLACE VIEW community_export.enrollments AS SELECT account_id AS lms_user_id, course_id, course_id AS course_name, role, active FROM fake_lms.e_old",
            LmsError::Unavailable,
        ),
        (
            "UPDATE fake_lms.accounts SET role = 'root' WHERE login = 'hocvien1'",
            "UPDATE fake_lms.accounts SET role = 'learner' WHERE login = 'hocvien1'",
            LmsError::BadData,
        ),
    ] {
        t.sql(breaks).await;
        assert_eq!(get().await, Err(want), "{breaks}");
        t.sql(fixes).await;
        assert!(get().await.is_ok(), "{fixes}");
    }
    t.sql("TRUNCATE fake_lms.accounts CASCADE").await;
    assert_eq!(get().await, Err(LmsError::Unavailable), "view users rỗng");
    let dead = DbLms::new("postgres://x@127.0.0.1:1/x").unwrap();
    assert_eq!(dead.introspect(id).await, Err(LmsError::Unavailable));
}

/// LMS đang khóa bảng (migration dài): trả lỗi sau 3 giây, không treo.
#[tokio::test]
async fn a_locked_lms_table_times_out() {
    let Some(t) = start().await else { return };
    let mut tx = t.admin.begin().await.unwrap();
    tx.execute("LOCK TABLE fake_lms.accounts IN ACCESS EXCLUSIVE MODE")
        .await
        .unwrap();
    let start = std::time::Instant::now();
    assert_eq!(
        t.lms.introspect(Uuid::now_v7()).await,
        Err(LmsError::Unavailable)
    );
    assert!(start.elapsed().as_secs() < 5, "{:?}", start.elapsed());
}

#[tokio::test]
async fn reader_role_sees_only_the_views_and_excess_rights_are_refused() {
    let Some(t) = start().await else { return };
    let reader = PgPool::connect(&t.url).await.unwrap();
    for q in [
        "SELECT password FROM fake_lms.accounts",
        "DELETE FROM community_export.sso_codes",
        "UPDATE community_export.users SET role = 'super_admin'",
    ] {
        assert!(reader.execute(q).await.is_err(), "{q}");
    }
    reader.close().await;
    let id = t.id("hocvien1").await;
    // Mỗi quyền thừa đều bị từ chối ngay từ lúc kết nối. PUBLIC để không đụng role dùng chung với test khác.
    t.sql("CREATE TABLE public.secret(x int)").await;
    for (grant, revoke) in [
        (
            "GRANT SELECT ON public.secret TO PUBLIC",
            "REVOKE ALL ON public.secret FROM PUBLIC",
        ),
        (
            "GRANT INSERT ON community_export.sso_codes TO PUBLIC",
            "REVOKE ALL ON community_export.sso_codes FROM PUBLIC",
        ),
    ] {
        t.sql(grant).await;
        assert_eq!(
            DbLms::new(&t.url).unwrap().introspect(id).await,
            Err(LmsError::Unavailable),
            "{grant}"
        );
        t.sql(revoke).await;
        assert!(
            DbLms::new(&t.url).unwrap().introspect(id).await.is_ok(),
            "{revoke}"
        );
    }
    let superuser = DbLms::new(&t.url.replace("community_reader", "postgres")).unwrap();
    assert_eq!(superuser.introspect(id).await, Err(LmsError::Unavailable));
}

#[test]
fn remote_lms_needs_verified_tls() {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let _g = rt.enter();
    assert!(DbLms::new("postgres://r@127.0.0.1:5432/lms").is_ok());
    assert!(DbLms::new("postgres://r@lms.test/lms").is_err());
    assert!(DbLms::new("postgres://r@lms.test/lms?sslmode=require").is_err());
    assert!(DbLms::new("postgres://r@lms.test/lms?sslmode=verify-full").is_ok());
}

#[tokio::test]
async fn passwords_are_required_and_guessing_is_limited() {
    let Some(t) = start().await else { return };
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
        t.login("hocvien1", t.password("hocvien1")).await.status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    // Tài khoản khác không bị vạ lây.
    assert_eq!(
        t.login("hocvien2", t.password("hocvien2")).await.status(),
        StatusCode::SEE_OTHER
    );
}

#[tokio::test]
async fn page_rejects_injected_parameters() {
    let Some(t) = start().await else { return };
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

/// View dùng cho LMS thật (deploy/lms/community_views.sql) trên bản rút gọn của bốn bảng LMS, có bật RLS như bản thật.
#[tokio::test]
async fn views_for_the_real_lms_schema() {
    let Some(t) = start().await else { return };
    t.sql(
        "DROP SCHEMA community_export CASCADE;
         CREATE TYPE app_role AS ENUM ('super_admin','lms_admin','instructor','learner','org_manager');
         CREATE TYPE course_status AS ENUM ('draft','published','unpublished','archived');
         CREATE TYPE enrollment_status AS ENUM ('active','completed','withdrawn','moi');
         CREATE TABLE organizations (id uuid PRIMARY KEY, name text NOT NULL);
         CREATE TABLE profiles (id uuid PRIMARY KEY, email text NOT NULL, full_name text, role app_role NOT NULL, organization_id uuid, is_active boolean NOT NULL);
         CREATE TABLE courses (id uuid PRIMARY KEY, title text NOT NULL, status course_status NOT NULL, instructor_id uuid);
         CREATE TABLE enrollments (user_id uuid, course_id uuid, status enrollment_status NOT NULL, UNIQUE (user_id, course_id));
         ALTER TABLE profiles ENABLE ROW LEVEL SECURITY; ALTER TABLE organizations ENABLE ROW LEVEL SECURITY;
         ALTER TABLE courses ENABLE ROW LEVEL SECURITY; ALTER TABLE enrollments ENABLE ROW LEVEL SECURITY;",
    )
    .await;
    t.sql(include_str!("../../../deploy/lms/community_views.sql"))
        .await;
    t.sql(include_str!("../../../deploy/lms/community_export.sql"))
        .await;
    let id = |n: u128| Uuid::from_u128(n);
    t.sql(&format!(
        "INSERT INTO organizations VALUES ('{org}', 'Đơn vị');
         INSERT INTO profiles VALUES ('{hv}', 'a@x', 'Học viên', 'learner', '{org}', true), ('{gv}', 'b@x', 'Giảng viên', 'instructor', NULL, true),
           ('{khoa}', 'c@x', NULL, 'learner', NULL, false);
         INSERT INTO courses VALUES ('{c1}', 'Đang học', 'published', '{gv}'), ('{c2}', 'Đã xong', 'archived', NULL), ('{c3}', 'Đã rút', 'published', NULL),
           ('{c4}', 'Trạng thái lạ', 'published', NULL), ('{c5}', 'Nháp', 'draft', '{gv}');
         INSERT INTO enrollments VALUES ('{hv}', '{c1}', 'active'), ('{hv}', '{c2}', 'completed'), ('{hv}', '{c3}', 'withdrawn'), ('{hv}', '{c4}', 'moi'), ('{gv}', '{c1}', 'withdrawn');",
        org = id(9), hv = id(1), gv = id(2), khoa = id(3), c1 = id(11), c2 = id(12), c3 = id(13), c4 = id(14), c5 = id(15)
    ))
    .await;
    let courses = |i: lms_contract::LmsIdentity| -> Vec<(String, String, bool)> {
        i.enrollments
            .into_iter()
            .map(|e| (e.course_name, e.role, e.active))
            .collect()
    };
    let row = |n: &str, r: &str, a: bool| (n.to_string(), r.to_string(), a);
    let hv = t.lms.introspect(id(1)).await.unwrap();
    assert_eq!(
        (hv.display_name.as_str(), hv.role.as_str(), hv.is_active),
        ("Học viên", "learner", true)
    );
    assert_eq!(hv.organization.as_ref().unwrap().org_id, id(9).to_string());
    assert_eq!(
        courses(hv),
        [
            row("Đang học", "learner", true),
            row("Đã xong", "learner", true),
            row("Đã rút", "learner", false),
            row("Trạng thái lạ", "learner", false)
        ]
    );
    // Giảng viên từng ghi danh rồi rút vẫn là giảng viên; khóa nháp chưa có cộng đồng.
    assert_eq!(
        courses(t.lms.introspect(id(2)).await.unwrap()),
        [row("Đang học", "instructor", true)]
    );
    assert!(!t.lms.introspect(id(3)).await.unwrap().is_active);
    // Role đọc không chạm được bảng gốc (email).
    let reader = PgPool::connect(&t.url).await.unwrap();
    assert!(reader.execute("SELECT email FROM profiles").await.is_err());
    reader.close().await;
}
