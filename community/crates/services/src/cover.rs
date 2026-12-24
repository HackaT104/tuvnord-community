//! Ảnh bìa khóa học chép từ LMS (ADR-030): lưu, đổi, bỏ và đọc lại theo mã băm.
use std::collections::HashMap;

use sha2::{Digest, Sha256};
use sqlx::PgPool;

use crate::qa::ServiceError;

/// Khớp với CHECK ở migration 0019.
pub const MAX_COVER: usize = 4 * 1024 * 1024;

pub fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Mã khóa học ở LMS → mã băm của ảnh đang lưu.
pub async fn known(pool: &PgPool) -> Result<HashMap<String, String>, ServiceError> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT lms_ref, hash FROM course_covers")
        .fetch_all(pool)
        .await?;
    Ok(rows.into_iter().collect())
}

pub async fn save(
    pool: &PgPool,
    lms_ref: &str,
    mime: &str,
    bytes: &[u8],
) -> Result<(), ServiceError> {
    sqlx::query(
        "INSERT INTO course_covers(lms_ref, hash, mime, bytes) VALUES ($1,$2,$3,$4)
         ON CONFLICT (lms_ref) DO UPDATE SET hash = EXCLUDED.hash, mime = EXCLUDED.mime, bytes = EXCLUDED.bytes, updated_at = now()",
    )
    .bind(lms_ref)
    .bind(hash(bytes))
    .bind(mime)
    .bind(bytes)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn remove(pool: &PgPool, lms_ref: &str) -> Result<(), ServiceError> {
    sqlx::query("DELETE FROM course_covers WHERE lms_ref = $1")
        .bind(lms_ref)
        .execute(pool)
        .await?;
    Ok(())
}

/// (loại tệp, nội dung).
pub async fn get(pool: &PgPool, hash: &str) -> Result<(String, Vec<u8>), ServiceError> {
    sqlx::query_as("SELECT mime, bytes FROM course_covers WHERE hash = $1 LIMIT 1")
        .bind(hash)
        .fetch_optional(pool)
        .await?
        .ok_or(ServiceError::NotFound)
}
