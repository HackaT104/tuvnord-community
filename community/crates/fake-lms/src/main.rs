use std::env;

use sqlx::PgPool;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let pool = PgPool::connect(&env::var("FAKE_LMS_DATABASE_URL")?).await?;
    // `fake-lms init <số học viên>`: dựng database trống, in "tên đăng nhập<TAB>mật khẩu".
    let args: Vec<String> = env::args().collect();
    if args.get(1).is_some_and(|a| a == "init") {
        let n = args
            .get(2)
            .ok_or("dùng: fake-lms init <số học viên>")?
            .parse()?;
        for (login, password) in fake_lms::init(&pool, n).await? {
            println!("{login}\t{password}");
        }
        return Ok(());
    }
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let lms = fake_lms::FakeLms::new(pool, &env::var("COMMUNITY_CALLBACK_URL")?)?;
    let addr = env::var("BIND").unwrap_or_else(|_| "127.0.0.1:8091".into());
    let listener = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!(%addr, "LMS GIẢ đang chạy; không dùng cho production");
    axum::serve(listener, fake_lms::router(lms)).await?;
    Ok(())
}
