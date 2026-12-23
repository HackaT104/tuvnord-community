//! Số liệu vận hành dạng Prometheus, ở cổng riêng chỉ nghe trong máy (`METRICS_BIND`). Không có dữ liệu cá nhân.
use std::{
    fmt::Write,
    net::SocketAddr,
    sync::{
        Arc,
        atomic::{AtomicI64, AtomicU64, Ordering::Relaxed},
    },
};

use axum::{
    Router,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
    routing::get,
};
use services::community::SyncStats;
use sqlx::PgPool;

use crate::AppState;

#[derive(Default)]
pub struct Metrics {
    /// Số yêu cầu theo nhóm mã trả lời: 1xx … 5xx.
    http: [AtomicU64; 5],
    /// Giây Unix của lượt đồng bộ LMS gần nhất không có lỗi nào; 0 = chưa có.
    sync_ok_at: AtomicI64,
    sync_failed: AtomicU64,
    sync_held: AtomicU64,
}

impl Metrics {
    /// `None` = cả lượt bị lỗi. Lượt không giữ được khóa (tiến trình khác đang làm) thì không tính.
    pub fn sync_done(&self, st: Option<&SyncStats>) {
        match st {
            Some(s) if !s.leader => {}
            Some(s) => {
                self.sync_failed.store(s.failed as u64, Relaxed);
                self.sync_held.store(s.held as u64, Relaxed);
                if s.failed == 0 && s.held == 0 {
                    self.sync_ok_at.store(lms_contract::now_secs(), Relaxed);
                }
            }
            None => self.sync_failed.store(1, Relaxed),
        }
    }
}

pub async fn count_requests(State(s): State<AppState>, req: Request, next: Next) -> Response {
    let r = next.run(req).await;
    if let Some(c) = s
        .metrics
        .http
        .get(usize::from(r.status().as_u16() / 100).wrapping_sub(1))
    {
        c.fetch_add(1, Relaxed);
    }
    r
}

#[derive(Clone)]
struct Ops {
    app: AppState,
    /// Role worker: outbox và attachments không đọc được qua RLS của role ứng dụng.
    worker: PgPool,
}

pub fn router(app: AppState, worker: PgPool) -> Router {
    Router::new()
        .route("/metrics", get(metrics))
        .with_state(Ops { app, worker })
}

/// Từ chối địa chỉ ngoài máy: trang này không có đăng nhập.
pub fn parse_bind(v: &str) -> Result<SocketAddr, String> {
    let a: SocketAddr = v.parse().map_err(|e| format!("METRICS_BIND: {e}"))?;
    if !a.ip().is_loopback() {
        return Err("METRICS_BIND phải là địa chỉ nội bộ máy (127.0.0.1)".into());
    }
    Ok(a)
}

async fn metrics(State(o): State<Ops>) -> Response {
    match render(&o).await {
        Ok(t) => ([(header::CONTENT_TYPE, "text/plain; version=0.0.4")], t).into_response(),
        Err(e) => {
            tracing::error!(error = %e, "không đọc được số liệu vận hành");
            StatusCode::SERVICE_UNAVAILABLE.into_response()
        }
    }
}

async fn render(o: &Ops) -> Result<String, sqlx::Error> {
    let (waiting, oldest, dead): (i64, f64, i64) = sqlx::query_as(
        "SELECT count(*) FILTER (WHERE attempts < $1),
                coalesce(extract(epoch FROM now() - min(created_at) FILTER (WHERE attempts < $1)), 0)::float8,
                count(*) FILTER (WHERE attempts >= $1)
         FROM outbox WHERE processed_at IS NULL",
    )
    .bind(store::outbox::MAX_ATTEMPTS)
    .fetch_one(&o.worker)
    .await?;
    let (scan, scan_oldest, scan_failing): (i64, f64, i64) = sqlx::query_as(
        "SELECT count(*), coalesce(extract(epoch FROM now() - min(created_at)), 0)::float8, count(*) FILTER (WHERE scan_attempts > 0)
         FROM attachments WHERE scan = 'pending'",
    )
    .fetch_one(&o.worker)
    .await?;
    let m: &Arc<Metrics> = &o.app.metrics;
    let pool = o.app.db.pool();
    let mut t = String::new();
    let mut put = |name: &str, kind: &str, help: &str, v: f64| {
        let _ = writeln!(t, "# HELP {name} {help}\n# TYPE {name} {kind}\n{name} {v}");
    };
    put(
        "community_outbox_pending",
        "gauge",
        "Su kien chua xu ly",
        waiting as f64,
    );
    put(
        "community_outbox_oldest_seconds",
        "gauge",
        "Tuoi su kien cho lau nhat",
        oldest,
    );
    put(
        "community_outbox_dead",
        "gauge",
        "Su kien da het so lan thu",
        dead as f64,
    );
    put(
        "community_scan_pending",
        "gauge",
        "Tep cho quet virus",
        scan as f64,
    );
    put(
        "community_scan_oldest_seconds",
        "gauge",
        "Tuoi tep cho quet lau nhat",
        scan_oldest,
    );
    put(
        "community_scan_failing",
        "gauge",
        "Tep da quet hong it nhat mot lan",
        scan_failing as f64,
    );
    put(
        "community_lms_sync_last_ok_timestamp_seconds",
        "gauge",
        "Luot dong bo LMS gan nhat khong loi",
        m.sync_ok_at.load(Relaxed) as f64,
    );
    put(
        "community_lms_sync_failed",
        "gauge",
        "So nguoi loi o luot dong bo gan nhat",
        m.sync_failed.load(Relaxed) as f64,
    );
    put(
        "community_lms_sync_held",
        "gauge",
        "So nguoi dang bi hoan khoa vi so lieu LMS bat thuong",
        m.sync_held.load(Relaxed) as f64,
    );
    put(
        "community_ws_connections",
        "gauge",
        "Ket noi WebSocket",
        o.app.hub.connections() as f64,
    );
    put(
        "community_db_connections",
        "gauge",
        "Ket noi DB cua pool chinh",
        f64::from(pool.size()),
    );
    put(
        "community_db_connections_idle",
        "gauge",
        "Ket noi DB dang ranh",
        pool.num_idle() as f64,
    );
    if let Some(s) = &o.app.uploads.store {
        put(
            "community_upload_bytes",
            "gauge",
            "Dung luong tep dinh kem",
            s.used() as f64,
        );
        put(
            "community_upload_bytes_max",
            "gauge",
            "Tran dung luong tep dinh kem",
            s.max_total() as f64,
        );
    }
    let _ = writeln!(
        t,
        "# HELP community_http_requests_total Yeu cau theo nhom ma tra loi\n# TYPE community_http_requests_total counter"
    );
    for (i, c) in m.http.iter().enumerate() {
        let _ = writeln!(
            t,
            "community_http_requests_total{{class=\"{}xx\"}} {}",
            i + 1,
            c.load(Relaxed)
        );
    }
    Ok(t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metrics_only_listen_inside_the_machine() {
        assert!(parse_bind("127.0.0.1:9100").is_ok());
        assert!(parse_bind("0.0.0.0:9100").is_err());
        assert!(parse_bind("10.0.0.5:9100").is_err());
    }
}
