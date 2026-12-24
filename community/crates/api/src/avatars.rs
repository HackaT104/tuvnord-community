use axum::{
    Json,
    extract::{Query, State},
    http::HeaderMap,
};
use serde::{Deserialize, Serialize};
use services::avatar::{self, UserAvatar};
use uuid::Uuid;

use crate::{
    AppState,
    error::{ApiError, AppError},
    session::authenticate,
};

const MAX_IDS: usize = 50;

#[derive(Debug, Serialize, Deserialize, utoipa::ToSchema)]
pub struct AvatarBody {
    /// 1–24; `null` = dùng chữ tắt tên. Phải có mặt: thiếu trường thì báo lỗi chứ không xóa ảnh.
    #[serde(deserialize_with = "Option::deserialize")]
    #[schema(required = true)]
    pub avatar: Option<i16>,
}

#[utoipa::path(put, path = "/api/me/avatar", operation_id = "set_my_avatar", tag = "identity", request_body = AvatarBody,
    responses((status = 200, body = AvatarBody), (status = 401, body = ApiError), (status = 422, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn set_mine(
    State(s): State<AppState>,
    headers: HeaderMap,
    Json(b): Json<AvatarBody>,
) -> Result<Json<AvatarBody>, AppError> {
    let p = authenticate(&s, &headers).await?;
    avatar::set(&s.db, p.user_id, b.avatar).await?;
    Ok(Json(b))
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct AvatarQuery {
    /// Id người dùng cách nhau bằng dấu phẩy, tối đa 50.
    pub ids: String,
}

#[utoipa::path(get, path = "/api/avatars", operation_id = "list_avatars", tag = "identity", params(AvatarQuery),
    responses((status = 200, body = Vec<UserAvatar>, description = "Bỏ qua người chưa chọn ảnh hoặc không chung cộng đồng"),
              (status = 400, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list(
    State(s): State<AppState>,
    Query(q): Query<AvatarQuery>,
    headers: HeaderMap,
) -> Result<Json<Vec<UserAvatar>>, AppError> {
    let p = authenticate(&s, &headers).await?;
    let ids: Vec<Uuid> = q
        .ids
        .split(',')
        .take(MAX_IDS + 1)
        .map(str::parse)
        .collect::<Result<_, _>>()
        .map_err(|_| AppError::BadRequest("Mã người dùng không hợp lệ"))?;
    if ids.len() > MAX_IDS {
        return Err(AppError::BadRequest("Tối đa 50 người mỗi lần"));
    }
    Ok(Json(avatar::of_users(&s.db, p.user_id, &ids).await?))
}
