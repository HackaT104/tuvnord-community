#![allow(clippy::unwrap_used)]
mod common;
use axum::http::StatusCode;
use common::*;

fn value(text: &str, name: &str) -> f64 {
    text.lines()
        .find_map(|l| l.strip_prefix(&format!("{name} ")))
        .unwrap_or_else(|| panic!("thiếu {name}\n{text}"))
        .parse()
        .unwrap()
}

#[tokio::test]
async fn metrics_report_real_backlog_and_are_not_public() {
    let Some(e) = setup().await else { return };
    let ops = community_api::ops::router(e.state.clone(), e.worker.clone());
    let cookie = login_ok(&e, ident(true)).await;
    assert_eq!(
        send(&e.app, get("/metrics", Some(&cookie))).await.0,
        StatusCode::NOT_FOUND
    );
    sqlx::query("INSERT INTO outbox(event_type,payload,created_at,attempts) VALUES ('x','{}',now()-interval '90 seconds',0),('x','{}',now(),10)")
        .execute(&e.seeder)
        .await
        .unwrap();
    let t = send(&ops, get("/metrics", None)).await.2;
    assert_eq!(value(&t, "community_outbox_pending"), 1.0);
    assert!(
        (90.0..150.0).contains(&value(&t, "community_outbox_oldest_seconds")),
        "{t}"
    );
    assert_eq!(value(&t, "community_outbox_dead"), 1.0);
    assert_eq!(value(&t, "community_scan_pending"), 0.0);
    assert_eq!(
        value(&t, "community_lms_sync_last_ok_timestamp_seconds"),
        0.0
    );
    assert!(value(&t, "community_http_requests_total{class=\"4xx\"}") >= 1.0);
    assert!(!t.contains("Học viên"));

    use services::community::SyncStats;
    let bad = SyncStats {
        leader: true,
        failed: 5,
        held: 3,
        ..Default::default()
    };
    e.state.metrics.sync_done(Some(&bad));
    let t = send(&ops, get("/metrics", None)).await.2;
    assert_eq!(
        (
            value(&t, "community_lms_sync_failed"),
            value(&t, "community_lms_sync_held")
        ),
        (5.0, 3.0)
    );
    assert_eq!(
        value(&t, "community_lms_sync_last_ok_timestamp_seconds"),
        0.0,
        "lượt lỗi không tính là thành công"
    );
    e.state.metrics.sync_done(Some(&SyncStats {
        leader: true,
        ..Default::default()
    }));
    let t = send(&ops, get("/metrics", None)).await.2;
    assert!(value(&t, "community_lms_sync_last_ok_timestamp_seconds") > 1.7e9);
    assert_eq!(value(&t, "community_lms_sync_failed"), 0.0);
}
