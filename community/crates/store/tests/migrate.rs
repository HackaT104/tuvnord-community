#![allow(clippy::unwrap_used)]
use sqlx::{Executor, PgPool};
use store::migrate::{self, MigrateError};
use uuid::Uuid;

#[tokio::test]
async fn migrate_is_repeatable_and_refuses_wrong_role_or_newer_db() {
    let (Ok(admin), Ok(hp)) = (
        std::env::var("TEST_ADMIN_URL"),
        std::env::var("TEST_HOST_PORT"),
    ) else {
        eprintln!("SKIPPED migrate tests: env not set");
        return;
    };
    let name = format!("jobs_{}", Uuid::now_v7().simple());
    let ap = PgPool::connect(&admin).await.unwrap();
    ap.execute(format!("CREATE DATABASE {name} OWNER community_owner").as_str())
        .await
        .unwrap();
    let url = |role: &str| format!("postgres://{role}@{hp}/{name}");
    let app = PgPool::connect_lazy(&url("community_app")).unwrap();

    assert!(matches!(
        migrate::assert_current(&app).await,
        Err(MigrateError::Missing)
    ));
    assert!(matches!(
        migrate::run(&url("postgres")).await,
        Err(MigrateError::Role(_))
    ));
    assert_eq!(
        migrate::run(&url("community_owner")).await.unwrap(),
        (0, migrate::latest())
    );
    // Role ứng dụng (role mà API dùng) đọc được phiên bản và quyền đã được cấp.
    migrate::assert_current(&app).await.unwrap();
    app.execute("SELECT 1 FROM users").await.unwrap();
    assert!(
        app.execute("DELETE FROM _sqlx_migrations").await.is_err(),
        "API không được sửa phiên bản"
    );
    assert!(
        app.execute("DELETE FROM _sqlx_migrations").await.is_err(),
        "API không được sửa phiên bản"
    );
    let l = migrate::latest();
    assert_eq!(
        migrate::run(&url("community_owner")).await.unwrap(),
        (l, l),
        "chạy lại vô hại"
    );

    let owner = PgPool::connect(&url("community_owner")).await.unwrap();
    owner.execute("DELETE FROM _sqlx_migrations WHERE version = (SELECT max(version) FROM _sqlx_migrations)").await.unwrap();
    assert!(matches!(
        migrate::assert_current(&app).await,
        Err(MigrateError::Older { .. })
    ));
    owner
        .execute("INSERT INTO _sqlx_migrations(version,description,success,checksum,execution_time) VALUES (99999,'moi',true,'',0)")
        .await
        .unwrap();
    // Quay lui: API cũ vẫn chạy với database mới hơn; lệnh migration cũ thì không.
    migrate::assert_current(&app).await.unwrap();
    assert!(matches!(
        migrate::run(&url("community_owner")).await,
        Err(MigrateError::Newer { db: 99999, .. })
    ));
}

/// 0017: cộng đồng có từ trước cũng nhận chuyên mục mặc định, trừ nơi đã có chỗ cho mọi thành viên đăng.
#[tokio::test]
async fn existing_communities_get_a_category_everyone_can_post_in() {
    let (Ok(admin), Ok(hp)) = (
        std::env::var("TEST_ADMIN_URL"),
        std::env::var("TEST_HOST_PORT"),
    ) else {
        eprintln!("SKIPPED migrate tests: env not set");
        return;
    };
    let name = format!("jobs_{}", Uuid::now_v7().simple());
    let ap = PgPool::connect(&admin).await.unwrap();
    ap.execute(format!("CREATE DATABASE {name} OWNER community_owner").as_str())
        .await
        .unwrap();
    let owner = PgPool::connect(&format!("postgres://community_owner@{hp}/{name}"))
        .await
        .unwrap();
    let all = sqlx::migrate!("../../migrations");
    let mut old = sqlx::migrate!("../../migrations");
    old.migrations = all
        .iter()
        .filter(|m| m.version <= 16)
        .cloned()
        .collect::<Vec<_>>()
        .into();
    old.run(&owner).await.unwrap();
    owner
        .execute(
            "INSERT INTO communities(id,kind,lms_ref,slug,name) SELECT gen_random_uuid(),'course',s,s,s FROM unnest(ARRAY['trong','co-san','chi-staff']) s;
             INSERT INTO categories(id,community_id,slug,name,posting) SELECT gen_random_uuid(),id,'cu','Cũ',CASE slug WHEN 'co-san' THEN 'everyone' ELSE 'staff' END FROM communities WHERE slug <> 'trong'",
        )
        .await
        .unwrap();
    all.run(&owner).await.unwrap();
    let got: Vec<(String, String)> = sqlx::query_as(
        "SELECT c.slug, string_agg(k.slug || ':' || k.posting, ',' ORDER BY k.slug) FROM communities c JOIN categories k ON k.community_id = c.id GROUP BY 1 ORDER BY 1",
    )
    .fetch_all(&owner)
    .await
    .unwrap();
    let want = [
        ("chi-staff", "cu:staff,thao-luan-chung:everyone"),
        ("co-san", "cu:everyone"),
        ("trong", "thao-luan-chung:everyone"),
    ];
    assert_eq!(
        got,
        want.map(|(a, b)| (a.to_string(), b.to_string())).to_vec()
    );
}
