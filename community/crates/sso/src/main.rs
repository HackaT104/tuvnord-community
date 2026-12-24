use std::{env, time::Duration};

use community_sso::{Config, Mode, Sso, router};
use sqlx::{PgPool, postgres::PgPoolOptions};

fn pool(url: &str) -> Result<PgPool, sqlx::Error> {
    PgPoolOptions::new()
        .max_connections(2)
        .acquire_timeout(Duration::from_secs(3))
        .idle_timeout(Duration::from_secs(60))
        .connect_lazy(url)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    let var = |k: &str| env::var(k).map_err(|_| format!("thiếu biến {k}"));
    let or = |k: &str, d: &str| env::var(k).unwrap_or_else(|_| d.into());
    let sso = Sso::new(Config {
        pool: pool(&var("SSO_DATABASE_URL")?)?,
        avatars: env::var("AVATAR_DATABASE_URL")
            .ok()
            .map(|u| pool(&u))
            .transpose()?,
        me_url: or("LMS_ME_URL", "http://127.0.0.1:8080/api/v1/me"),
        me_id: or("LMS_ME_ID_POINTER", "/user/profile/id"),
        cookie: or("LMS_COOKIE", "lms_session"),
        login_url: var("LMS_LOGIN_URL")?,
        callback: var("COMMUNITY_CALLBACK_URL")?,
        mode: Mode::parse(&or("SSO_MODE", "off"), &or("SSO_PILOT_USERS", ""))?,
    })?;
    let addr = or("BIND", "127.0.0.1:8093");
    let l = tokio::net::TcpListener::bind(&addr).await?;
    tracing::info!(%addr, "community-sso đang chạy");
    axum::serve(l, router(sso)).await?;
    Ok(())
}
