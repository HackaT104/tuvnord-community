//! Ảnh đại diện chọn từ bộ dựng sẵn.
use serde::Serialize;
use store::Db;
use uuid::Uuid;

use crate::community::my_communities_from;
use crate::qa::ServiceError;

/// Số ảnh trong bộ; khớp CHECK ở migration 0015 và `web/src/assets/avatars`.
pub const COUNT: i16 = 24;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, sqlx::FromRow, utoipa::ToSchema)]
pub struct UserAvatar {
    pub user_id: Uuid,
    /// 1–24
    pub avatar: i16,
}

pub async fn set(db: &Db, user_id: Uuid, avatar: Option<i16>) -> Result<(), ServiceError> {
    if avatar.is_some_and(|a| !(1..=COUNT).contains(&a)) {
        return Err(ServiceError::Invalid("Ảnh đại diện không hợp lệ"));
    }
    sqlx::query("UPDATE users SET avatar = $2 WHERE id = $1")
        .bind(user_id)
        .bind(avatar)
        .execute(db.pool())
        .await?;
    Ok(())
}

/// Chỉ trả người đã chọn ảnh và là chính mình hoặc từng ở chung một cộng đồng đang mở của người xem.
/// Không xét hạn của người kia: bài cũ của người đã rời vẫn hiện, nên ảnh của họ cũng vậy.
pub async fn of_users(
    db: &Db,
    viewer: Uuid,
    ids: &[Uuid],
) -> Result<Vec<UserAvatar>, ServiceError> {
    let mut tx = db.begin_as(viewer).await?;
    let rows = sqlx::query_as(concat!(
        "WITH mine AS MATERIALIZED (SELECT c.id ",
        my_communities_from!(),
        ")
         SELECT u.id AS user_id, u.avatar FROM users u
         WHERE u.id = ANY($2) AND u.avatar IS NOT NULL AND u.status <> 'deleted'
           AND (u.id = $1 OR EXISTS (SELECT 1 FROM memberships o WHERE o.user_id = u.id AND o.community_id IN (SELECT id FROM mine)))"
    ))
    .bind(viewer)
    .bind(ids)
    .fetch_all(&mut *tx)
    .await?;
    tx.rollback().await?;
    Ok(rows)
}
