//! Rate limit cửa sổ cố định lưu trong PG (ADR-012). LƯU Ý: ADR nói "cửa sổ trượt"; bản này là
//! cửa sổ cố định (đơn giản, nguyên tử, cho phép tối đa 2× limit ở ranh giới cửa sổ).
use sqlx::PgPool;

#[derive(Debug, PartialEq, Eq)]
pub enum Decision {
    Allowed { remaining: i32 },
    Limited,
}

/// Tăng bộ đếm của `bucket` trong cửa sổ hiện tại và quyết định. Một câu lệnh ⇒ nguyên tử khi đồng thời.
pub async fn hit(
    pool: &PgPool,
    bucket: &str,
    limit: i32,
    window_secs: i32,
) -> Result<Decision, sqlx::Error> {
    let hits: i32 = sqlx::query_scalar(
        "INSERT INTO rate_limits(bucket, window_start, hits)
         VALUES ($1, to_timestamp(floor(extract(epoch FROM now()) / $2) * $2), 1)
         ON CONFLICT (bucket, window_start) DO UPDATE SET hits = rate_limits.hits + 1
         RETURNING hits",
    )
    .bind(bucket)
    .bind(window_secs as f64)
    .fetch_one(pool)
    .await?;
    Ok(if hits > limit {
        Decision::Limited
    } else {
        Decision::Allowed {
            remaining: limit - hits,
        }
    })
}
