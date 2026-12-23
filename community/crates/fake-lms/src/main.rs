use std::{env, io::Write, os::unix::fs::OpenOptionsExt};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // `fake-lms init <tệp> <số học viên>`: tạo tài khoản thử với mật khẩu ngẫu nhiên. Không ghi đè tệp đã có.
    let args: Vec<String> = env::args().collect();
    if args.get(1).is_some_and(|a| a == "init") {
        let [_, _, path, n] = &args[..] else {
            return Err("dùng: fake-lms init <tệp> <số học viên>".into());
        };
        let data = serde_json::to_vec_pretty(&fake_lms::generate(n.parse()?))?;
        std::fs::File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)?
            .write_all(&data)?;
        return Ok(());
    }
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let lms = fake_lms::FakeLms::new(
        env::var("FAKE_LMS_USERS")?.into(),
        &env::var("LMS_HMAC_KEYS")?,
        &env::var("COMMUNITY_CALLBACK_URL")?,
    )?;
    let addr = env::var("BIND").unwrap_or_else(|_| "127.0.0.1:8091".into());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!(%addr, "LMS GIẢ đang chạy; không dùng cho production");
    axum::serve(listener, fake_lms::router(lms)).await?;
    Ok(())
}
