use std::{env, time::Duration};

use community_scan::{ClamScan, check_db_age, run_once};
use sqlx::postgres::PgPoolOptions;

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let db = PgPoolOptions::new()
        .max_connections(2)
        .connect(&env::var("SCAN_DATABASE_URL")?)
        .await?;
    store::Db::new(db.clone()).assert_role_safe(true).await?; // không chạy bằng superuser
    let dir = std::path::PathBuf::from(env::var("UPLOAD_DIR")?);
    let var = |k: &str, d: &str| env::var(k).unwrap_or_else(|_| d.into());
    let clam = ClamScan {
        bin: var("CLAMSCAN_BIN", "/usr/bin/clamscan").into(),
        db: var("CLAMAV_DB_DIR", "/var/lib/clamav").into(),
        lock: env::var_os("SCAN_LOCK").map(Into::into),
        startup: Duration::from_secs(120),
        per_file: Duration::from_secs(25),
    };
    let every = Duration::from_secs(var("SCAN_INTERVAL_SECS", "15").parse()?);
    // 19 giờ UTC = 2 giờ sáng Việt Nam.
    let rescan_hour: u64 = var("SCAN_RESCAN_HOUR_UTC", "19").parse()?;
    tracing::info!(dir = %dir.display(), "trình quét virus đã chạy");
    let mut checked: Option<std::time::Instant> = None;
    loop {
        if checked.is_none_or(|t| t.elapsed() > Duration::from_secs(6 * 3600)) {
            check_db_age(&clam);
            checked = Some(std::time::Instant::now());
        }
        let hour = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_secs()
            / 3600
            % 24;
        match run_once(&db, &dir, &clam, hour == rescan_hour).await {
            // Còn việc thì làm tiếp ngay. Lượt hỏng thì nghỉ, để không nạp bộ mẫu 1 GB liên tục.
            Ok(Some(r)) => {
                tracing::info!(?r, "đã quét một đợt");
                if r.failed == 0 {
                    continue;
                }
            }
            Ok(None) => {}
            Err(e) => tracing::error!(error = %e, "quét virus bị lỗi"),
        }
        tokio::time::sleep(every).await;
    }
}
