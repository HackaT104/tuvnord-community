//! Outbox bền + dispatcher. Một dispatcher tại một thời điểm (advisory lock theo transaction) để giữ thứ tự id.
use sqlx::{PgPool, Postgres, Transaction};

pub const MAX_ATTEMPTS: i32 = 10;
const DISPATCH_LOCK_KEY: i64 = 0x434F_4D4D_4F42; // "COMMOB"

#[derive(Debug, Clone)]
pub struct OutboxEvent {
    pub id: i64,
    pub event_type: String,
    pub payload: serde_json::Value,
    pub attempts: i32,
}

/// Ghi sự kiện trong CÙNG transaction với thay đổi nghiệp vụ.
pub async fn enqueue(
    tx: &mut Transaction<'_, Postgres>,
    event_type: &str,
    payload: &serde_json::Value,
) -> Result<i64, sqlx::Error> {
    sqlx::query_scalar("INSERT INTO outbox(event_type, payload) VALUES ($1, $2) RETURNING id")
        .bind(event_type)
        .bind(payload)
        .fetch_one(&mut **tx)
        .await
}

#[derive(Debug, PartialEq, Eq)]
pub enum Batch {
    /// Không giữ được khóa: dispatcher khác đang chạy.
    NotLeader,
    Done {
        ok: usize,
        failed: usize,
    },
}

/// Xử lý tối đa `limit` sự kiện chưa xử lý, theo thứ tự id. Handler lỗi ⇒ tăng attempts + lùi thời gian
/// (sự kiện sau vẫn được xử lý: thứ tự chỉ được bảo đảm cho các sự kiện thành công lần đầu).
/// Sự kiện quá MAX_ATTEMPTS không được lấy nữa (cần dọn/điều tra thủ công).
pub async fn dispatch_batch<F, Fut>(
    pool: &PgPool,
    limit: i64,
    mut handler: F,
) -> Result<Batch, sqlx::Error>
where
    F: FnMut(OutboxEvent) -> Fut,
    Fut: Future<Output = Result<(), String>>,
{
    let mut tx = pool.begin().await?;
    let got: bool = sqlx::query_scalar("SELECT pg_try_advisory_xact_lock($1)")
        .bind(DISPATCH_LOCK_KEY)
        .fetch_one(&mut *tx)
        .await?;
    if !got {
        return Ok(Batch::NotLeader);
    }
    let rows: Vec<(i64, String, serde_json::Value, i32)> = sqlx::query_as(
        "SELECT id, event_type, payload, attempts FROM outbox
         WHERE processed_at IS NULL AND next_attempt_at <= now() AND attempts < $1
         ORDER BY id LIMIT $2",
    )
    .bind(MAX_ATTEMPTS)
    .bind(limit)
    .fetch_all(&mut *tx)
    .await?;
    let (mut ok, mut failed) = (0, 0);
    for (id, event_type, payload, attempts) in rows {
        let ev = OutboxEvent {
            id,
            event_type,
            payload,
            attempts,
        };
        match handler(ev).await {
            Ok(()) => {
                sqlx::query("UPDATE outbox SET processed_at = now() WHERE id = $1")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                ok += 1;
            }
            Err(e) => {
                tracing::warn!(id, error = %e, "outbox handler failed");
                sqlx::query("UPDATE outbox SET attempts = attempts + 1, next_attempt_at = now() + make_interval(secs => least(power(2, attempts + 1), 300)) WHERE id = $1")
                    .bind(id)
                    .execute(&mut *tx)
                    .await?;
                failed += 1;
            }
        }
    }
    tx.commit().await?;
    Ok(Batch::Done { ok, failed })
}
