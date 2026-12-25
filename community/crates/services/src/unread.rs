//! Chưa đọc theo từng cộng đồng (migration 0020): số trên chuông, trên nút Tin nhắn và dấu "có tin mới" cạnh tên cộng đồng.
use serde::Serialize;
use store::Db;
use uuid::Uuid;

use crate::qa::ServiceError;

#[derive(Debug, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct CommunityUnread {
    pub community_id: Uuid,
    pub notifications: i64,
    /// Tin nhắn trò chuyện, tối đa 100; bỏ kênh và chủ đề đã tắt tiếng.
    pub messages: i64,
}

/// Chỉ các cộng đồng có thứ chưa đọc.
pub async fn by_community(db: &Db, user: Uuid) -> Result<Vec<CommunityUnread>, ServiceError> {
    let mut tx = db.begin_as(user).await?;
    let v = sqlx::query_as(
        "SELECT community_id, notifications, messages FROM unread_by_community() WHERE notifications + messages > 0",
    )
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(v)
}
