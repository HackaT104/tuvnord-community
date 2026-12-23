use axum::{
    Json,
    extract::{Path, State},
    http::HeaderMap,
};
use services::community::MyCommunity;
use uuid::Uuid;

use crate::{AppState, error::AppError, session};

#[utoipa::path(get, path = "/api/communities", operation_id = "list_my_communities", tag = "communities",
    responses((status = 200, body = Vec<MyCommunity>), (status = 401, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list(
    State(s): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<MyCommunity>>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::community::list_mine(&s.db, p.user_id).await?,
    ))
}

#[utoipa::path(get, path = "/api/communities/{id}", operation_id = "get_community", tag = "communities",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = MyCommunity), (status = 401, body = crate::error::ApiError),
              (status = 404, body = crate::error::ApiError, description = "Không tồn tại hoặc không phải thành viên (gộp)")),
    security(("sessionCookie" = [])))]
pub async fn get_one(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<MyCommunity>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::community::get_mine(&s.db, p.user_id, id).await?,
    ))
}
