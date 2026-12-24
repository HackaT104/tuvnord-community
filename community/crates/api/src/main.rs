use std::{env, sync::Arc};

use axum::serve::ListenerExt;
use community_api::{AppState, attachments::Uploads, lms::db::DbLms, ops, router};
use sqlx::postgres::{PgConnectOptions, PgPoolOptions};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    // Cấu hình sai thì dừng ngay, trước khi chạm database.
    let covers = env::var("LMS_HTTP_URL")
        .ok()
        .map(|v| community_api::covers::Lms::new(&v))
        .transpose()?;
    let lms = Arc::new(DbLms::new(&env::var("LMS_DATABASE_URL")?)?);
    let metrics = Arc::new(ops::Metrics::default());
    let metrics_bind = env::var("METRICS_BIND")
        .ok()
        .map(|v| ops::parse_bind(&v))
        .transpose()?;
    let url = env::var("DATABASE_URL")?;
    // Giới hạn chờ kết nối (3 s) và thời gian truy vấn (statement_timeout) ⇒ quá tải trả 503 nhanh thay vì xếp hàng tới 30 s.
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .acquire_timeout(std::time::Duration::from_secs(3))
        .connect_with(
            url.parse::<PgConnectOptions>()?
                .options([("statement_timeout", "10000")]),
        )
        .await?;
    let mut db = store::Db::new(pool);
    // Tìm kiếm: pool riêng (role SELECT-only, BYPASSRLS) để dùng được index FTS; không đặt thì tìm kiếm chạy qua RLS (chậm hơn nhiều).
    if let Ok(search_url) = env::var("SEARCH_DATABASE_URL") {
        let sp = PgPoolOptions::new()
            .max_connections(5)
            .acquire_timeout(std::time::Duration::from_secs(2))
            .connect_with(
                search_url
                    .parse::<PgConnectOptions>()?
                    .options([("statement_timeout", "3000")]),
            )
            .await?;
        db = db.with_search_pool(sp);
    }
    // Từ chối chạy nếu role bỏ qua RLS.
    db.assert_role_safe(false).await?;
    db.assert_search_role_safe().await?;
    store::migrate::assert_current(db.pool()).await?;
    // Đồng bộ định kỳ membership từ LMS (5 phút/lần; khóa advisory ngăn chạy trùng).
    let sync_lms = lms.clone();
    let sync_db = db.clone();
    let sync_metrics = metrics.clone();
    let mut policy = services::community::SyncPolicy::default();
    if let Ok(v) = env::var("LMS_SYNC_MAX_LOCK_PERCENT") {
        policy.max_lock_percent = v.parse()?;
        if !(1..=100).contains(&policy.max_lock_percent) {
            return Err("LMS_SYNC_MAX_LOCK_PERCENT phải từ 1 đến 100".into());
        }
    }
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(std::time::Duration::from_secs(300));
        loop {
            tick.tick().await;
            let r = services::community::sync_stale(&sync_db, sync_lms.as_ref(), policy).await;
            sync_metrics.sync_done(r.as_ref().ok());
            match r {
                Ok(st) => tracing::info!(?st, "membership sync"),
                Err(e) => tracing::error!(error = %e, "membership sync failed"),
            }
        }
    });
    let uploads = uploads_from_env().await?;
    match covers {
        Some(c) => {
            tokio::spawn(community_api::covers::run(
                c,
                db.pool().clone(),
                uploads.clone(),
            ));
        }
        None => tracing::warn!("LMS_HTTP_URL chưa đặt: không chép ảnh bìa khóa học"),
    }
    // Worker thông báo: role riêng (BYPASSRLS, quyền hẹp). Không cấu hình ⇒ KHÔNG có thông báo mới (sự kiện vẫn nằm trong outbox, không mất).
    let mut worker = None;
    match env::var("WORKER_DATABASE_URL") {
        Ok(url) => {
            let wp = PgPoolOptions::new()
                .max_connections(3)
                .connect_with(
                    url.parse::<PgConnectOptions>()?
                        .options([("statement_timeout", "30000")]),
                )
                .await?;
            store::Db::new(wp.clone()).assert_role_safe(true).await?;
            worker = Some(wp.clone());
            let rp = wp.clone();
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(std::time::Duration::from_secs(3600));
                loop {
                    tick.tick().await;
                    match store::retention::purge(&rp).await {
                        Ok(n) => tracing::info!(?n, "đã dọn dữ liệu hết hạn"),
                        Err(e) => tracing::error!(error = %e, "dọn dữ liệu hết hạn bị lỗi"),
                    }
                }
            });
            tokio::spawn(community_api::attachments::sweeper(
                wp.clone(),
                uploads.clone(),
            ));
            tokio::spawn(async move {
                let mut tick = tokio::time::interval(std::time::Duration::from_secs(2));
                loop {
                    tick.tick().await;
                    // Còn việc (lô đầy) ⇒ xử lý liên tục, không chờ tick 2 s: thông lượng không bị chặn ở 100 sự kiện/2 s.
                    loop {
                        match services::notify::process_batch(&wp, 100).await {
                            Ok(store::outbox::Batch::Done { ok, failed }) => {
                                if ok + failed > 0 {
                                    tracing::info!(ok, failed, "outbox batch");
                                }
                                if ok + failed < 100 {
                                    break;
                                }
                            }
                            Ok(_) => break,
                            Err(e) => {
                                tracing::error!(error = %e, "outbox dispatch failed");
                                break;
                            }
                        }
                    }
                }
            });
        }
        Err(_) => tracing::warn!(
            "WORKER_DATABASE_URL chưa đặt: thông báo sẽ không được sinh (outbox vẫn giữ sự kiện)"
        ),
    }
    let mut rt = realtime::Config::default();
    if let Ok(n) = env::var("WS_MAX_CONNS") {
        rt.max_conns = n.parse()?;
    }
    let state = AppState {
        db,
        lms,
        lms_authorize_url: env::var("LMS_AUTHORIZE_URL")?,
        allowed_origin: env::var("ALLOWED_ORIGIN")?,
        secure_cookies: env::var("INSECURE_COOKIES").is_err(),
        trust_proxy: env::var("TRUST_PROXY").is_ok(),
        limits: Default::default(),
        // Pool tìm kiếm 5 kết nối + tối đa 3 yêu cầu chờ; thêm nữa ⇒ 503 ngay thay vì xếp hàng (ADR-018).
        search_gate: Arc::new(tokio::sync::Semaphore::new(8)),
        hub: community_api::ws::ChatHub::new(rt),
        uploads,
        // Cả văn phòng/lớp học có thể chung một IP và cùng nối lại; mỗi lần bắt tay chỉ mất vài chục ms.
        ws_pending: community_api::ratelimit::PerKey::new(200),
        metrics,
    };
    if let Some(addr) = metrics_bind {
        let wp = worker.ok_or("METRICS_BIND cần WORKER_DATABASE_URL")?;
        let l = tokio::net::TcpListener::bind(addr).await?;
        let r = ops::router(state.clone(), wp);
        tokio::spawn(async move {
            if let Err(e) = axum::serve(l, r).await {
                tracing::error!(error = %e, "cổng số liệu vận hành đã dừng");
            }
        });
    }
    tokio::spawn(community_api::ws::dispatcher(state.clone()));
    tokio::spawn(community_api::ws::session_sweeper(state.clone()));
    let hub = state.hub.clone();
    let addr = env::var("BIND").unwrap_or_else(|_| "127.0.0.1:8090".into());
    // Tắt Nagle: hai khung nhỏ liên tiếp (sự kiện rồi ack) nếu không sẽ chờ delayed ACK ~40 ms (đo ở T3).
    let listener = listen(addr.parse()?)?.tap_io(|c| {
        if let Err(e) = c.set_nodelay(true) {
            tracing::debug!(error = %e, "set_nodelay");
        }
    });
    tracing::info!(%addr, "listening");
    // SIGTERM/SIGINT: ngừng nhận mới, đóng WebSocket (1012), chờ request đang chạy — tối đa 15 s rồi thoát.
    let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
    let server = tokio::spawn(
        axum::serve(
            listener,
            router(state).into_make_service_with_connect_info::<std::net::SocketAddr>(),
        )
        .with_graceful_shutdown(async move {
            let _ = stop_rx.await;
        })
        .into_future(),
    );
    let abort = server.abort_handle();
    let mut server = std::pin::pin!(server);
    tokio::select! {
        r = &mut server => return Ok(r??), // không tự dừng trừ khi lỗi
        () = signal() => {}
    }
    tracing::info!(ws = hub.connections(), "đang tắt");
    let _ = stop_tx.send(());
    let limit = std::time::Duration::from_secs(15);
    let (ws_ok, http) = tokio::join!(hub.shutdown(limit), tokio::time::timeout(limit, server));
    if !ws_ok || http.is_err() {
        abort.abort();
        tracing::warn!(
            ws_ok,
            http_ok = http.is_ok(),
            "hết giờ chờ, thoát cưỡng bức"
        );
    }
    tracing::info!("đã tắt");
    Ok(())
}

/// `UPLOAD_DIR`: thư mục riêng, ngoài web root. Không đặt ⇒ tính năng đính kèm tắt (503), phần còn lại vẫn chạy.
async fn uploads_from_env() -> Result<Uploads, Box<dyn std::error::Error>> {
    let Ok(dir) = env::var("UPLOAD_DIR") else {
        tracing::warn!("UPLOAD_DIR chưa đặt: không nhận tệp đính kèm");
        return Ok(Uploads::disabled());
    };
    let max_mb: u64 = env::var("UPLOAD_MAX_TOTAL_MB").map_or(Ok(10_240), |v| v.parse())?;
    Ok(Uploads::open(dir.into(), max_mb * 1024 * 1024).await?)
}

async fn signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let Ok(mut term) = signal(SignalKind::terminate()) else {
        return std::future::pending().await;
    };
    tokio::select! {
        _ = term.recv() => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}

/// Bộ đệm gửi TCP có trần (kernel nhân đôi giá trị này; socket nhận kế thừa từ socket nghe). Mặc định Linux tự nới tới 4 MB
/// mỗi kết nối: client không chịu đọc sẽ ngốn RAM kernel, không hiện trong RSS và không làm đầy hàng đợi của hub (đo ở T3).
fn listen(addr: std::net::SocketAddr) -> std::io::Result<tokio::net::TcpListener> {
    let s = if addr.is_ipv4() {
        tokio::net::TcpSocket::new_v4()?
    } else {
        tokio::net::TcpSocket::new_v6()?
    };
    s.set_reuseaddr(true)?;
    s.set_send_buffer_size(64 * 1024)?;
    s.bind(addr)?;
    s.listen(1024)
}
