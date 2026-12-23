//! Dọn dữ liệu phụ trợ đã hết tác dụng. Chạy bằng role worker, mỗi giờ. Không đụng tới nội dung người dùng.
use sqlx::PgPool;

/// (tên, câu xóa theo lô). Mỗi lô là một transaction ngắn ⇒ không giữ khóa lâu.
const RULES: [(&str, &str); 5] = [
    // Cửa sổ dài nhất đang dùng là 1 giờ.
    (
        "rate_limits",
        "DELETE FROM rate_limits WHERE ctid = ANY (ARRAY(
           SELECT ctid FROM rate_limits WHERE window_start < now() - interval '1 day' LIMIT $1))",
    ),
    // Client chỉ gửi lại cùng khóa trong lúc trang còn mở.
    (
        "idempotency_keys",
        "DELETE FROM idempotency_keys WHERE ctid = ANY (ARRAY(
           SELECT ctid FROM idempotency_keys WHERE created_at < now() - interval '2 days' LIMIT $1))",
    ),
    (
        "sessions",
        "DELETE FROM sessions WHERE ctid = ANY (ARRAY(
           SELECT ctid FROM sessions WHERE expires_at < now() - interval '7 days' LIMIT $1))",
    ),
    // Mã chỉ sống tối đa 5 phút ở LMS.
    (
        "sso_used_codes",
        "DELETE FROM sso_used_codes WHERE ctid = ANY (ARRAY(
           SELECT ctid FROM sso_used_codes WHERE used_at < now() - interval '1 day' LIMIT $1))",
    ),
    // Chỉ sự kiện ĐÃ xử lý; sự kiện hỏng (quá số lần thử) giữ lại để điều tra.
    (
        "outbox",
        "DELETE FROM outbox WHERE ctid = ANY (ARRAY(
           SELECT ctid FROM outbox WHERE processed_at < now() - interval '7 days' LIMIT $1))",
    ),
];
const BATCH: i64 = 5000;

/// Trả về số hàng đã xóa theo bảng.
pub async fn purge(worker: &PgPool) -> Result<Vec<(&'static str, u64)>, sqlx::Error> {
    let mut out = vec![];
    for (name, sql) in RULES {
        let mut total = 0;
        loop {
            let n = sqlx::query(sql)
                .bind(BATCH)
                .execute(worker)
                .await?
                .rows_affected();
            total += n;
            if n < BATCH as u64 {
                break;
            }
        }
        out.push((name, total));
    }
    Ok(out)
}
