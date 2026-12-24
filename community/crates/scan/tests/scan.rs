#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Chạy `clamscan` THẬT với một bộ mẫu thử chỉ có EICAR (nạp tức thì). Tỷ lệ phát hiện virus thật không thuộc phạm vi test này.
use std::{
    os::unix::fs::PermissionsExt,
    path::{Path, PathBuf},
    time::Duration,
};

use community_scan::{ClamScan, Report, check_db_age, run_once};
use sqlx::{Executor, PgPool, postgres::PgPoolOptions};
use uuid::Uuid;

struct T {
    scan: PgPool,
    su: PgPool,
    worker: PgPool,
    dir: PathBuf,
    community: Uuid,
    user: Uuid,
    staff: Uuid,
}
impl Drop for T {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

async fn setup() -> Option<T> {
    let (Ok(admin), Ok(hp)) = (
        std::env::var("TEST_ADMIN_URL"),
        std::env::var("TEST_HOST_PORT"),
    ) else {
        eprintln!("SKIPPED scan tests: env not set");
        return None;
    };
    if !Path::new("/usr/bin/clamscan").exists() {
        eprintln!("SKIPPED scan tests: chưa cài clamscan");
        return None;
    }
    let name = format!("api_{}", Uuid::now_v7().simple());
    let one = |url: String| async move {
        PgPoolOptions::new()
            .max_connections(2)
            .connect(&url)
            .await
            .unwrap()
    };
    one(admin)
        .await
        .execute(format!("CREATE DATABASE {name} OWNER community_owner").as_str())
        .await
        .unwrap();
    let owner = one(format!("postgres://community_owner@{hp}/{name}")).await;
    sqlx::migrate!("../../migrations")
        .run(&owner)
        .await
        .unwrap();
    owner
        .execute(include_str!("../../../deploy/db/grants.sql"))
        .await
        .unwrap();
    let t = T {
        scan: one(format!("postgres://community_scan@{hp}/{name}")).await,
        su: one(format!("postgres://postgres@{hp}/{name}")).await,
        worker: one(format!("postgres://community_worker@{hp}/{name}")).await,
        dir: std::env::temp_dir().join(format!("scan_{}", Uuid::now_v7().simple())),
        community: Uuid::now_v7(),
        user: Uuid::now_v7(),
        staff: Uuid::now_v7(),
    };
    std::fs::create_dir_all(&t.dir).unwrap();
    sqlx::query(
        "INSERT INTO communities(id,kind,lms_ref,slug,name) VALUES ($1,'course','a','a','a')",
    )
    .bind(t.community)
    .execute(&t.su)
    .await
    .unwrap();
    for (u, role) in [(t.user, "member"), (t.staff, "moderator")] {
        sqlx::query("INSERT INTO users(id,lms_user_id,display_name,role_cache) VALUES ($1,$1,'x','learner')")
            .bind(u)
            .execute(&t.su)
            .await
            .unwrap();
        sqlx::query("INSERT INTO memberships(community_id,user_id,role,source,access) VALUES ($1,$2,$3,'manual','full')")
            .bind(t.community)
            .bind(u)
            .bind(role)
            .execute(&t.su)
            .await
            .unwrap();
    }
    Some(t)
}

impl T {
    /// None = có hàng nhưng không có tệp trên đĩa.
    async fn file(&self, data: Option<&[u8]>) -> Uuid {
        let id = Uuid::now_v7();
        sqlx::query("INSERT INTO attachments(id,community_id,uploader_id,kind,mime,name,size_bytes,sha256) VALUES ($1,$2,$3,'pdf','application/pdf','a.pdf',9,'x'::bytea)")
            .bind(id)
            .bind(self.community)
            .bind(self.user)
            .execute(&self.su)
            .await
            .unwrap();
        if let Some(d) = data {
            let p = services::attachments::path(&self.dir, id);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, d).unwrap();
        }
        id
    }
    async fn state(&self, id: Uuid) -> (String, i32) {
        sqlx::query_as("SELECT scan, scan_attempts FROM attachments WHERE id = $1")
            .bind(id)
            .fetch_one(&self.su)
            .await
            .unwrap()
    }
    async fn sql(&self, q: &str) {
        sqlx::query(q).execute(&self.su).await.unwrap();
    }
    async fn run(&self, c: &ClamScan) -> Option<Report> {
        run_once(&self.scan, &self.dir, c, false).await.unwrap()
    }
    /// Trình quét giả bằng shell, để tạo các kiểu hỏng.
    fn fake(&self, script: &str) -> ClamScan {
        let bin = self.dir.join(format!("fake-{}", Uuid::now_v7().simple()));
        std::fs::write(&bin, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&bin, std::fs::Permissions::from_mode(0o755)).unwrap();
        ClamScan { bin, ..real() }
    }
}

fn real() -> ClamScan {
    ClamScan {
        bin: "/usr/bin/clamscan".into(),
        db: Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/clamdb"),
        lock: None,
        startup: Duration::from_secs(30),
        per_file: Duration::from_secs(5),
    }
}

const OK: &[u8] = b"%PDF-1.4\ntrailer<<>>\n%%EOF\n";
/// Chuỗi thử chuẩn của ngành (vô hại), ghép lúc chạy để kho mã không bị phần mềm diệt virus báo nhầm.
fn eicar() -> Vec<u8> {
    let mut v = b"%PDF-1.4\n".to_vec();
    v.extend(
        ["EICAR-STANDARD-", "ANTIVIRUS-TEST-", "FILE"]
            .concat()
            .bytes(),
    );
    v
}

#[tokio::test]
async fn real_clamscan_opens_clean_files_and_blocks_the_rest() {
    let Some(t) = setup().await else { return };
    let clean = t.file(Some(OK)).await;
    let bad = t.file(Some(&eicar())).await;
    let missing = t.file(None).await;
    assert_eq!(
        t.run(&real()).await,
        Some(Report {
            clean: 1,
            blocked: 1,
            failed: 1
        })
    );
    assert_eq!(t.state(clean).await, ("clean".into(), 0));
    assert_eq!(t.state(bad).await.0, "infected");
    assert_eq!(
        t.state(missing).await,
        ("pending".into(), 1),
        "thiếu tệp thì vẫn khóa"
    );
    // Tệp hỏng chưa tới hạn thử lại: không nạp bộ mẫu lần nữa.
    assert_eq!(t.run(&real()).await, None);
}

/// Mọi cách hỏng của trình quét đều giữ tệp ở trạng thái khóa.
#[tokio::test]
async fn a_broken_scanner_never_opens_a_file() {
    let Some(t) = setup().await else { return };
    let id = t.file(Some(OK)).await;
    let all_ok = "for f in \"$@\"; do echo \"$f: OK\"; done";
    let mut slow = t.fake("exec sleep 60");
    slow.startup = Duration::ZERO;
    slow.per_file = Duration::from_secs(1);
    let cases = [
        t.fake("exit 0"),                         // im lặng nhưng báo thành công
        t.fake(&format!("{all_ok}; kill -9 $$")), // bị giết (hết RAM) sau khi đã in kết quả
        t.fake(&format!("{all_ok}; exit 40")),
        ClamScan {
            bin: "/khong/co".into(),
            ..real()
        },
        ClamScan {
            db: "/khong/co".into(),
            ..real()
        },
    ];
    for (i, c) in cases.iter().enumerate() {
        t.sql("UPDATE attachments SET scan_attempts = 0").await;
        assert_eq!(t.run(c).await.unwrap().failed, 1, "trường hợp {i}");
        assert_eq!(t.state(id).await, ("pending".into(), 1), "trường hợp {i}");
    }
    let err = tokio::time::timeout(
        Duration::from_secs(10),
        slow.scan(&[services::attachments::path(&t.dir, id)]),
    )
    .await
    .expect("phải tự dừng");
    assert!(err.is_err());
}

/// Một tệp làm trình quét sập không được chặn những tệp khác: sau lần hỏng chung, mỗi tệp quét riêng.
#[tokio::test]
async fn one_poison_file_does_not_block_the_others() {
    let Some(t) = setup().await else { return };
    let good = t.file(Some(OK)).await;
    let poison = t.file(Some(b"%PDF-1.4 POISON")).await;
    let c = t.fake("for f in \"$@\"; do case $f in -*|*/clamdb) continue;; esac; if /bin/grep -q POISON \"$f\"; then kill -9 $$; fi; echo \"$f: OK\"; done");
    assert_eq!(t.run(&c).await.unwrap().failed, 2);
    for _ in 0..2 {
        t.sql(
            "UPDATE attachments SET scanned_at = now() - interval '2 hours' WHERE scan = 'pending'",
        )
        .await;
        t.run(&c).await;
    }
    assert_eq!(t.state(good).await.0, "clean");
    assert_eq!(t.state(poison).await.0, "pending");
}

#[tokio::test]
async fn freshclam_lock_is_respected_and_old_signatures_are_reported() {
    let Some(t) = setup().await else { return };
    let id = t.file(Some(OK)).await;
    let mut c = real();
    let lock = t.dir.join("lock");
    c.lock = Some(lock.clone());
    let held = std::fs::File::create(&lock).unwrap();
    held.lock().unwrap();
    assert_eq!(t.run(&c).await, None);
    assert_eq!(
        t.state(id).await,
        ("pending".into(), 0),
        "không tính là lần hỏng"
    );
    // unlock chứ không chỉ đóng: tiến trình con do test khác vừa fork có thể còn giữ bản sao của tệp khóa.
    held.unlock().unwrap();
    assert_eq!(t.run(&c).await.unwrap().clean, 1);

    assert!(!check_db_age(&c), "không có daily");
    c.db = t.dir.clone();
    let daily = std::fs::File::create(t.dir.join("daily.cvd")).unwrap();
    assert!(check_db_age(&c));
    daily
        .set_modified(std::time::SystemTime::now() - Duration::from_secs(8 * 86_400))
        .unwrap();
    assert!(!check_db_age(&c));
}

/// Quét lại ban đêm: tệp từng sạch mà nay bị phát hiện thì khóa lại; quét lại bị lỗi thì không khóa nhầm tệp đang dùng.
#[tokio::test]
async fn rescan_blocks_files_found_later() {
    let Some(t) = setup().await else { return };
    let bad = t.file(Some(&eicar())).await;
    let ok = t.file(Some(OK)).await;
    let old = t.file(Some(&eicar())).await;
    t.sql("UPDATE attachments SET scan = 'clean', scanned_at = now() - interval '1 day'")
        .await;
    sqlx::query("UPDATE attachments SET created_at = now() - interval '31 days' WHERE id = $1")
        .bind(old)
        .execute(&t.su)
        .await
        .unwrap();
    assert_eq!(t.run(&real()).await, None, "ngoài giờ thì không quét lại");
    async fn again(t: &T) -> Option<Report> {
        run_once(&t.scan, &t.dir, &real(), true).await.unwrap()
    }
    assert_eq!(again(&t).await.unwrap().blocked, 1);
    assert_eq!(again(&t).await, None, "mỗi đêm một lần");
    assert_eq!(t_state(&t.su, bad).await, "infected");
    assert_eq!(t_state(&t.su, ok).await, "clean");
    assert_eq!(t_state(&t.su, old).await, "clean");
}
async fn t_state(db: &PgPool, id: Uuid) -> String {
    sqlx::query_scalar("SELECT scan FROM attachments WHERE id = $1")
        .bind(id)
        .fetch_one(db)
        .await
        .unwrap()
}

/// Tác giả luôn được báo; người điều hành chỉ được báo khi là virus. Tệp chưa đăng thì không báo ai.
#[tokio::test]
async fn author_and_staff_are_told_once() {
    let Some(t) = setup().await else { return };
    let q = Uuid::now_v7();
    sqlx::query("INSERT INTO questions(id,community_id,author_id,title,body_md,body_html) VALUES ($1,$2,$3,'Câu hỏi','x','x')")
        .bind(q).bind(t.community).bind(t.user).execute(&t.su).await.unwrap();
    for data in [eicar(), b"%PDF-1.4 KHOA".to_vec()] {
        let id = t.file(Some(&data)).await;
        sqlx::query("UPDATE attachments SET target_kind='question', target_id=$2, purge_after=NULL WHERE id=$1")
            .bind(id).bind(q).execute(&t.su).await.unwrap();
    }
    t.file(Some(&eicar())).await; // chưa đăng
    let c = t.fake("for f in \"$@\"; do case $f in -*|*/clamdb) continue;; esac; if /bin/grep -q KHOA \"$f\"; then echo \"$f: Heuristics.Encrypted.PDF FOUND\"; else echo \"$f: X.Y FOUND\"; fi; done; exit 1");
    assert_eq!(t.run(&c).await.unwrap().blocked, 3);
    services::notify::process_batch(&t.worker, 100)
        .await
        .unwrap();
    let mut got: Vec<(bool, String)> =
        sqlx::query_as("SELECT user_id = $1, type FROM notifications")
            .bind(t.staff)
            .fetch_all(&t.su)
            .await
            .unwrap();
    got.sort();
    assert_eq!(
        got,
        [
            (false, "file_blocked".to_string()),
            (false, "file_blocked".into()),
            (true, "file_infected".into())
        ]
    );
}

/// Role của trình quét không đọc được dữ liệu người dùng, kể cả khi bị chiếm quyền.
#[tokio::test]
async fn scanner_role_is_narrow() {
    let Some(t) = setup().await else { return };
    t.file(None).await;
    for q in [
        "SELECT 1 FROM users",
        "SELECT 1 FROM sessions",
        "SELECT 1 FROM questions",
        "SELECT name FROM attachments",
        "SELECT payload FROM outbox",
        "UPDATE attachments SET target_id = NULL",
        "DELETE FROM attachments",
        "INSERT INTO notifications(user_id) VALUES (NULL)",
    ] {
        let e = sqlx::query(q).execute(&t.scan).await.unwrap_err();
        assert!(e.to_string().contains("permission denied"), "{q}: {e}");
    }
}

/// Nâng cấp hệ thống đang có dữ liệu: ảnh cũ vẫn xem được, PDF cũ vào hàng chờ, FORCE RLS còn nguyên.
#[tokio::test]
async fn upgrade_keeps_old_images_open_and_queues_old_pdfs() {
    let Some(t) = setup().await else { return };
    let hp = std::env::var("TEST_HOST_PORT").unwrap();
    let name = format!("api_{}", Uuid::now_v7().simple());
    t.su.execute(format!("CREATE DATABASE {name} OWNER community_owner").as_str())
        .await
        .unwrap();
    let conn = |role: &str| {
        PgPoolOptions::new()
            .max_connections(1)
            .connect_lazy(&format!("postgres://{role}@{hp}/{name}"))
            .unwrap()
    };
    let (owner, su) = (conn("community_owner"), conn("postgres"));
    let all = sqlx::migrate!("../../migrations");
    for m in all.iter().filter(|m| m.version < 13) {
        owner.execute(sqlx::raw_sql(&m.sql)).await.unwrap();
    }
    let id = Uuid::now_v7();
    su.execute(format!("INSERT INTO communities(id,kind,lms_ref,slug,name) VALUES ('{id}','course','a','a','a');
        INSERT INTO users(id,lms_user_id,display_name,role_cache) VALUES ('{id}','{id}','x','learner');
        INSERT INTO attachments(id,community_id,uploader_id,kind,mime,name,size_bytes,sha256)
          SELECT gen_random_uuid(),'{id}','{id}',k,m,'a',1,'x' FROM (VALUES ('image','image/png'),('pdf','application/pdf')) v(k,m)").as_str())
        .await
        .unwrap();
    let m = all.iter().find(|m| m.version == 13).unwrap();
    owner.execute(sqlx::raw_sql(&m.sql)).await.unwrap();
    let got: Vec<(String, String)> =
        sqlx::query_as("SELECT kind, scan FROM attachments ORDER BY kind")
            .fetch_all(&su)
            .await
            .unwrap();
    assert_eq!(
        got,
        [
            ("image".to_string(), "clean".to_string()),
            ("pdf".into(), "pending".into())
        ]
    );
    let forced: bool = sqlx::query_scalar(
        "SELECT relforcerowsecurity FROM pg_class WHERE relname = 'attachments'",
    )
    .fetch_one(&su)
    .await
    .unwrap();
    assert!(forced);
}
