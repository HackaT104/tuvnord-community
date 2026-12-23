//! Chạy migration và kiểm tra lược đồ. Migration được nhúng vào binary nên luôn khớp với bản phát hành.
use sqlx::{Connection, PgConnection, PgPool, migrate::Migrator, postgres::PgConnectOptions};

pub static MIGRATOR: Migrator = sqlx::migrate!("../../migrations");
const GRANTS: &str = include_str!("../../../deploy/db/grants.sql");
const OWNER: &str = "community_owner";

pub fn latest() -> i64 {
    MIGRATOR.iter().map(|m| m.version).max().unwrap_or(0)
}

#[derive(Debug, thiserror::Error)]
pub enum MigrateError {
    #[error(
        "phải chạy bằng role {OWNER}, không phải {0}: bảng thuộc role khác thì RLS và quyền sẽ sai"
    )]
    Role(String),
    #[error(
        "database đang ở phiên bản {db}, mới hơn bản phát hành này ({code}). Dùng bản phát hành mới hơn"
    )]
    Newer { db: i64, code: i64 },
    #[error("database ở phiên bản {db}, bản phát hành cần {code}. Chạy community-migrate trước")]
    Older { db: i64, code: i64 },
    #[error("database chưa được khởi tạo bằng community-migrate")]
    Missing,
    #[error("migration: {0}")]
    Migrate(#[from] sqlx::migrate::MigrateError),
    #[error("database: {0}")]
    Db(#[from] sqlx::Error),
}

/// Áp migration còn thiếu rồi cấp quyền (chạy lại vô hại). Trả (phiên bản trước, sau).
pub async fn run(url: &str) -> Result<(i64, i64), MigrateError> {
    let opt = url
        .parse::<PgConnectOptions>()?
        // Không chờ khóa bảng vô hạn: chờ lâu thì mọi truy vấn sau cũng xếp hàng theo và cả hệ thống đứng.
        .options([("lock_timeout", "10000")]);
    let mut c = PgConnection::connect_with(&opt).await?;
    let role: String = sqlx::query_scalar("SELECT current_user::text")
        .fetch_one(&mut c)
        .await?;
    if role != OWNER {
        return Err(MigrateError::Role(role));
    }
    let before = version(&mut c).await?.unwrap_or(0);
    let code = latest();
    if before > code {
        return Err(MigrateError::Newer { db: before, code });
    }
    MIGRATOR.run_direct(&mut c).await?;
    sqlx::raw_sql(GRANTS).execute(&mut c).await?;
    let after = version(&mut c).await?.unwrap_or(0);
    c.close().await?;
    Ok((before, after))
}

async fn version(c: &mut PgConnection) -> Result<Option<i64>, sqlx::Error> {
    let has: bool = sqlx::query_scalar("SELECT to_regclass('public._sqlx_migrations') IS NOT NULL")
        .fetch_one(&mut *c)
        .await?;
    if !has {
        return Ok(None);
    }
    sqlx::query_scalar("SELECT max(version) FROM _sqlx_migrations WHERE success")
        .fetch_one(c)
        .await
}

/// Gọi lúc API khởi động. Database MỚI hơn mã thì vẫn chạy: đó là lúc quay lui bản phát hành, và migration luôn tương thích
/// ngược một phiên bản (ARCHITECTURE §9).
pub async fn assert_current(pool: &PgPool) -> Result<(), MigrateError> {
    let mut c = pool.acquire().await?;
    let db = version(&mut c).await?.ok_or(MigrateError::Missing)?;
    let code = latest();
    if db < code {
        return Err(MigrateError::Older { db, code });
    }
    if db > code {
        tracing::warn!(
            db,
            code,
            "database mới hơn mã đang chạy (bản phát hành đã được quay lui?)"
        );
    }
    Ok(())
}
