use axum::{
    Json,
    extract::{Query, State},
    http::HeaderMap,
};
use serde::Deserialize;
use services::feed::{FeedPage, Highlights};
use uuid::Uuid;

use crate::{
    AppState,
    error::{ApiError, AppError},
    session,
};

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct FeedParams {
    /// Chỉ lấy một cộng đồng; bỏ trống = mọi cộng đồng của tôi.
    pub community_id: Option<Uuid>,
    /// question | topic
    pub kind: Option<String>,
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct HighlightParams {
    pub community_id: Option<Uuid>,
}

#[utoipa::path(get, path = "/api/feed", operation_id = "list_feed", tag = "feed", params(FeedParams),
    responses((status = 200, body = FeedPage), (status = 401, body = ApiError), (status = 404, body = ApiError), (status = 422, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list(
    State(s): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<FeedParams>,
) -> Result<Json<FeedPage>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::feed::list(
            &s.db,
            p.user_id,
            q.community_id,
            q.kind.as_deref(),
            q.cursor.as_deref(),
            q.limit,
        )
        .await?,
    ))
}

#[utoipa::path(get, path = "/api/feed/highlights", operation_id = "feed_highlights", tag = "feed", params(HighlightParams),
    responses((status = 200, body = Highlights), (status = 401, body = ApiError), (status = 404, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn highlights(
    State(s): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HighlightParams>,
) -> Result<Json<Highlights>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::feed::highlights(&s.db, p.user_id, q.community_id).await?,
    ))
}
