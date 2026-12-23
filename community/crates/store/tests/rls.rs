#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Test tích hợp RLS qua pool SQLx thật. Cần:
//!   TEST_ADMIN_URL (superuser, tạo DB tạm), TEST_HOST_PORT (vd 127.0.0.1:55432)
//! Không có biến ⇒ test BỊ BỎ QUA và in cảnh báo rõ ràng (CI phải đặt biến).
use sqlx::{Executor, PgPool, postgres::PgPoolOptions};
use store::Db;
use uuid::Uuid;

async fn setup() -> Option<(PgPool, Db, Db, String)> {
    let admin = std::env::var("TEST_ADMIN_URL").ok()?;
    let hp = std::env::var("TEST_HOST_PORT").ok()?;
    let admin_pool = PgPoolOptions::new()
        .max_connections(2)
        .connect(&admin)
        .await
        .unwrap();
    let dbname = format!("rls_{}", Uuid::now_v7().simple());
    admin_pool
        .execute(format!("CREATE DATABASE {dbname} OWNER community_owner").as_str())
        .await
        .unwrap();
    let owner = PgPoolOptions::new()
        .max_connections(2)
        .connect(&format!("postgres://community_owner@{hp}/{dbname}"))
        .await
        .unwrap();
    sqlx::migrate!("../../migrations")
        .run(&owner)
        .await
        .unwrap();
    owner
        .execute(include_str!("../../../deploy/db/grants.sql"))
        .await
        .unwrap();
    // Seed bằng superuser (FORCE RLS áp dụng cả cho owner không phải superuser).
    let seeder = PgPoolOptions::new()
        .max_connections(2)
        .connect(&format!("postgres://postgres@{hp}/{dbname}"))
        .await
        .unwrap();
    let app = PgPoolOptions::new()
        .max_connections(5)
        .connect(&format!("postgres://community_app@{hp}/{dbname}"))
        .await
        .unwrap();
    Some((seeder, Db::new(app), Db::new(admin_pool), dbname))
}

async fn seed(owner: &PgPool) -> (Uuid, Uuid, Uuid, Uuid, Uuid, Uuid) {
    let (ca, cb) = (Uuid::now_v7(), Uuid::now_v7());
    let (ua, ub, uc, ux) = (
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
        Uuid::now_v7(),
    );
    for (c, slug) in [(ca, "a"), (cb, "b")] {
        sqlx::query(
            "INSERT INTO communities(id,kind,lms_ref,slug,name) VALUES ($1,'course',$2,$2,$2)",
        )
        .bind(c)
        .bind(slug)
        .execute(owner)
        .await
        .unwrap();
    }
    for (u, n) in [(ua, "A"), (ub, "B"), (uc, "C"), (ux, "X")] {
        sqlx::query("INSERT INTO users(id,lms_user_id,display_name,role_cache) VALUES ($1,gen_random_uuid(),$2,'learner')")
            .bind(u).bind(n).execute(owner).await.unwrap();
    }
    for (c, u) in [(ca, ua), (cb, ub), (ca, uc), (cb, uc)] {
        sqlx::query("INSERT INTO memberships(community_id,user_id,role,source) VALUES ($1,$2,'member','manual')")
            .bind(c).bind(u).execute(owner).await.unwrap();
    }
    for (c, u) in [(ca, ua), (cb, ub)] {
        sqlx::query("INSERT INTO questions(id,community_id,author_id,title,body_md,body_html) VALUES ($1,$2,$3,'Tiêu đề thử nghiệm','n','<p/>')")
            .bind(Uuid::now_v7()).bind(c).bind(u).execute(owner).await.unwrap();
    }
    (ca, cb, ua, ub, uc, ux)
}

async fn count(db: &Db, user: Option<Uuid>) -> i64 {
    let mut tx = match user {
        Some(u) => db.begin_as(u).await.unwrap(),
        None => db.begin_anonymous().await.unwrap(),
    };
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM questions")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    n
}

#[tokio::test]
async fn rls_isolation_through_sqlx_pool() {
    let Some((owner, app, admin, dbname)) = setup().await else {
        eprintln!("SKIPPED rls test: TEST_ADMIN_URL/TEST_HOST_PORT not set");
        return;
    };
    let (ca, _cb, ua, ub, uc, ux) = seed(&owner).await;

    app.assert_role_safe(false)
        .await
        .expect("community_app must be safe");
    assert!(
        admin.assert_role_safe(false).await.is_err(),
        "superuser must be rejected"
    );

    assert_eq!(count(&app, Some(ua)).await, 1);
    assert_eq!(count(&app, Some(ub)).await, 1);
    assert_eq!(count(&app, Some(uc)).await, 2);
    assert_eq!(count(&app, Some(ux)).await, 0, "non-member sees nothing");
    assert_eq!(count(&app, None).await, 0, "no user context fails closed");

    // Rò rỉ giữa các transaction trên cùng kết nối (pool 1 kết nối): SET LOCAL phải tự reset.
    let one = Db::new(
        PgPoolOptions::new()
            .max_connections(1)
            .connect(&format!(
                "postgres://community_app@{}/{dbname}",
                std::env::var("TEST_HOST_PORT").unwrap()
            ))
            .await
            .unwrap(),
    );
    assert_eq!(count(&one, Some(uc)).await, 2);
    assert_eq!(
        count(&one, None).await,
        0,
        "user context must not leak across transactions"
    );

    // Ghi vào community không phải thành viên bị chặn.
    let mut tx = app.begin_as(ub).await.unwrap();
    let r = sqlx::query("INSERT INTO questions(id,community_id,author_id,title,body_md,body_html) VALUES ($1,$2,$3,'Chèn trái phép','n','x')")
        .bind(Uuid::now_v7()).bind(ca).bind(ub).execute(&mut *tx).await;
    assert!(r.is_err(), "insert into foreign community must fail");
    drop(tx);
    // UPDATE hàng của community khác ảnh hưởng 0 dòng.
    let mut tx = app.begin_as(ub).await.unwrap();
    let n = sqlx::query("UPDATE questions SET title='HACKED title' WHERE community_id=$1")
        .bind(ca)
        .execute(&mut *tx)
        .await
        .unwrap()
        .rows_affected();
    assert_eq!(n, 0);
    tx.rollback().await.unwrap();

    drop(owner);
    drop(app);
    drop(one);
    admin
        .pool()
        .execute(format!("DROP DATABASE {dbname} WITH (FORCE)").as_str())
        .await
        .unwrap();
}
