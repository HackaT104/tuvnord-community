#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::sync::{Arc, Mutex};

use sqlx::{Executor, PgPool, postgres::PgPoolOptions};
use store::{
    outbox::{self, Batch},
    rate_limit::{self, Decision},
};
use uuid::Uuid;

async fn setup() -> Option<(PgPool, PgPool)> {
    let admin = std::env::var("TEST_ADMIN_URL").ok()?;
    let hp = std::env::var("TEST_HOST_PORT").ok()?;
    let ap = PgPoolOptions::new()
        .max_connections(1)
        .connect(&admin)
        .await
        .unwrap();
    let name = format!("jobs_{}", Uuid::now_v7().simple());
    ap.execute(format!("CREATE DATABASE {name} OWNER community_owner").as_str())
        .await
        .unwrap();
    let owner = PgPoolOptions::new()
        .max_connections(1)
        .connect(&format!("postgres://community_owner@{hp}/{name}"))
        .await
        .unwrap();
    sqlx::migrate!("../../migrations")
        .run(&owner)
        .await
        .unwrap();
    owner
        .execute(include_str!("../../../deploy/db/grants.sql"))
        .await
        .unwrap();
    // Worker role (BYPASSRLS) cho tác vụ nền.
    let worker = PgPoolOptions::new()
        .max_connections(10)
        .connect(&format!("postgres://community_worker@{hp}/{name}"))
        .await
        .unwrap();
    let seeder = PgPoolOptions::new()
        .max_connections(2)
        .connect(&format!("postgres://postgres@{hp}/{name}"))
        .await
        .unwrap();
    Some((worker, seeder))
}

#[tokio::test]
async fn rate_limit_basic_and_concurrent() {
    let Some((pool, _)) = setup().await else {
        eprintln!("SKIPPED jobs tests: env not set");
        return;
    };
    for i in 1..=3 {
        assert_eq!(
            rate_limit::hit(&pool, "post:u1", 3, 3600).await.unwrap(),
            Decision::Allowed { remaining: 3 - i }
        );
    }
    assert_eq!(
        rate_limit::hit(&pool, "post:u1", 3, 3600).await.unwrap(),
        Decision::Limited
    );
    assert_eq!(
        rate_limit::hit(&pool, "post:u2", 3, 3600).await.unwrap(),
        Decision::Allowed { remaining: 2 },
        "buckets independent"
    );
    // 50 yêu cầu đồng thời, limit 10 ⇒ đúng 10 được phép.
    let mut hs = vec![];
    for _ in 0..50 {
        let p = pool.clone();
        hs.push(tokio::spawn(async move {
            rate_limit::hit(&p, "login:ip:x", 10, 3600).await.unwrap()
        }));
    }
    let mut allowed = 0;
    for h in hs {
        if matches!(h.await.unwrap(), Decision::Allowed { .. }) {
            allowed += 1;
        }
    }
    assert_eq!(allowed, 10);
}

#[tokio::test]
async fn outbox_two_dispatchers_process_each_event_once_in_order() {
    let Some((pool, _)) = setup().await else {
        return;
    };
    for i in 0..300 {
        let mut tx = pool.begin().await.unwrap();
        outbox::enqueue(&mut tx, "test", &serde_json::json!({ "n": i }))
            .await
            .unwrap();
        tx.commit().await.unwrap();
    }
    let seen: Arc<Mutex<Vec<i64>>> = Arc::new(Mutex::new(vec![]));
    let mut workers = vec![];
    for _ in 0..2 {
        let (p, s) = (pool.clone(), seen.clone());
        workers.push(tokio::spawn(async move {
            let mut not_leader = 0;
            loop {
                let s2 = s.clone();
                let r = outbox::dispatch_batch(&p, 25, |ev| {
                    let s2 = s2.clone();
                    async move {
                        s2.lock().unwrap().push(ev.id);
                        Ok(())
                    }
                })
                .await
                .unwrap();
                match r {
                    Batch::NotLeader => {
                        not_leader += 1;
                        tokio::task::yield_now().await;
                    }
                    Batch::Done { ok: 0, failed: 0 } => return not_leader,
                    Batch::Done { .. } => {}
                }
            }
        }));
    }
    for w in workers {
        w.await.unwrap();
    }
    let ids = seen.lock().unwrap().clone();
    assert_eq!(ids.len(), 300, "mỗi sự kiện đúng một lần");
    assert!(ids.windows(2).all(|w| w[0] < w[1]), "đúng thứ tự id");
    let unprocessed: i64 =
        sqlx::query_scalar("SELECT count(*) FROM outbox WHERE processed_at IS NULL")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(unprocessed, 0);
}

#[tokio::test]
async fn outbox_failure_backoff_and_max_attempts() {
    let Some((pool, seeder)) = setup().await else {
        return;
    };
    let mut tx = pool.begin().await.unwrap();
    let id = outbox::enqueue(&mut tx, "boom", &serde_json::json!({}))
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let r = outbox::dispatch_batch(&pool, 10, |_| async { Err("fail".to_string()) })
        .await
        .unwrap();
    assert_eq!(r, Batch::Done { ok: 0, failed: 1 });
    // Ngay sau đó chưa đến hạn thử lại.
    assert_eq!(
        outbox::dispatch_batch(&pool, 10, |_| async { Ok(()) })
            .await
            .unwrap(),
        Batch::Done { ok: 0, failed: 0 }
    );
    let (att, delayed): (i32, bool) =
        sqlx::query_as("SELECT attempts, next_attempt_at > now() FROM outbox WHERE id=$1")
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!((att, delayed), (1, true));
    // Quá MAX_ATTEMPTS ⇒ không lấy lại.
    seeder
        .execute(
            format!(
                "UPDATE outbox SET attempts={}, next_attempt_at=now()",
                outbox::MAX_ATTEMPTS
            )
            .as_str(),
        )
        .await
        .unwrap();
    assert_eq!(
        outbox::dispatch_batch(&pool, 10, |_| async { Ok(()) })
            .await
            .unwrap(),
        Batch::Done { ok: 0, failed: 0 }
    );
}

#[tokio::test]
async fn outbox_event_rolls_back_with_business_tx() {
    let Some((pool, _)) = setup().await else {
        return;
    };
    let mut tx = pool.begin().await.unwrap();
    outbox::enqueue(&mut tx, "x", &serde_json::json!({}))
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM outbox")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

/// Dọn đúng thứ đã hết tác dụng, giữ mọi thứ còn dùng (kể cả sự kiện outbox hỏng hoặc chưa xử lý).
#[tokio::test]
async fn retention_deletes_only_expired_rows() {
    let Some((worker, seed)) = setup().await else {
        return;
    };
    seed.execute(
        "INSERT INTO users(id,lms_user_id,display_name,role_cache) VALUES ('00000000-0000-4000-8000-000000000001', gen_random_uuid(), 'A', 'learner');
         INSERT INTO rate_limits(bucket,window_start,hits) SELECT 'cu'||g, now()-interval '25 hours', 1 FROM generate_series(1,12001) g;
         INSERT INTO rate_limits(bucket,window_start,hits) VALUES ('moi', now()-interval '23 hours', 1);
         INSERT INTO idempotency_keys(user_id,key,request_hash,created_at) SELECT '00000000-0000-4000-8000-000000000001', k, 'x'::bytea, now()-a
           FROM (VALUES ('khoa-cu-1', interval '49 hours'), ('khoa-moi', interval '47 hours')) v(k,a);
         INSERT INTO sessions(id_hash,user_id,expires_at) SELECT sha256(k::bytea), '00000000-0000-4000-8000-000000000001', now()-a
           FROM (VALUES ('cu', interval '8 days'), ('moi', interval '6 days'), ('song', interval '-1 hour')) v(k,a);
         INSERT INTO sso_used_codes VALUES (sha256('cu'), now()-interval '25 hours'), (sha256('moi'), now()-interval '23 hours');
         INSERT INTO outbox(event_type,payload,created_at,processed_at,attempts) VALUES
           ('cu','{}',now()-interval '9 days',now()-interval '8 days',0),
           ('moi','{}',now()-interval '9 days',now()-interval '6 days',0),
           ('hong','{}',now()-interval '90 days',NULL,10);",
    )
    .await
    .unwrap();
    let n = store::retention::purge(&worker).await.unwrap();
    assert_eq!(
        n,
        [
            ("rate_limits", 12001),
            ("idempotency_keys", 1),
            ("sessions", 1),
            ("sso_used_codes", 1),
            ("outbox", 1)
        ]
    );
    let left: Vec<String> = sqlx::query_scalar(
        "SELECT bucket FROM rate_limits UNION ALL SELECT key FROM idempotency_keys
         UNION ALL SELECT event_type FROM outbox UNION ALL SELECT 'phien' FROM sessions UNION ALL SELECT 'ma' FROM sso_used_codes ORDER BY 1",
    )
    .fetch_all(&seed)
    .await
    .unwrap();
    assert_eq!(
        left,
        ["hong", "khoa-moi", "ma", "moi", "moi", "phien", "phien"]
    );
}
