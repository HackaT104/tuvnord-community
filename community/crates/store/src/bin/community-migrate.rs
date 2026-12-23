//! `MIGRATE_DATABASE_URL=postgres://community_owner@… community-migrate`. Không tự sao lưu: script triển khai làm việc đó trước.
#[tokio::main(flavor = "current_thread")]
async fn main() -> std::process::ExitCode {
    let Ok(url) = std::env::var("MIGRATE_DATABASE_URL") else {
        eprintln!("thiếu MIGRATE_DATABASE_URL");
        return 2.into();
    };
    match store::migrate::run(&url).await {
        Ok((a, b)) => {
            println!("database: phiên bản {a} -> {b}");
            0.into()
        }
        Err(e) => {
            eprintln!("LỖI: {e}");
            1.into()
        }
    }
}
