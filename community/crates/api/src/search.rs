use axum::{
    Json,
    extract::{Path, Query, State},
    http::HeaderMap,
};
use serde::Deserialize;
use services::search::{SearchPage, SimilarQuestion};
use uuid::Uuid;

use crate::{
    AppState,
    error::{ApiError, AppError},
    ratelimit, session,
};

#[derive(Deserialize, utoipa::IntoParams)]
pub struct SearchParams {
    /// Cú pháp: từ khóa, `tag:slug`, `user:"Tên"`, `is:answered`, `is:unanswered`. Tối đa 200 ký tự.
    q: String,
    /// Chỉ tìm trong một community (khuyến nghị). Bỏ trống = mọi community bạn được đọc.
    community_id: Option<Uuid>,
    /// Tối đa 200.
    offset: Option<i64>,
    limit: Option<i64>,
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct SimilarParams {
    title: String,
}

#[utoipa::path(get, path = "/api/search", operation_id = "search", tag = "search", params(SearchParams),
    responses((status = 200, body = SearchPage), (status = 401, body = ApiError), (status = 404, body = ApiError, description = "community_id không thuộc về bạn"),
              (status = 422, body = ApiError), (status = 429, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn search(
    State(s): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<SearchParams>,
) -> Result<Json<SearchPage>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    let _permit = s
        .search_gate
        .clone()
        .try_acquire_owned()
        .map_err(|_| AppError::Unavailable)?;
    ratelimit::check(&s, &format!("search:user:{}", p.user_id), s.limits.search).await?;
    Ok(Json(
        services::search::search(&s.db, p.user_id, &q.q, q.community_id, q.offset, q.limit).await?,
    ))
}

#[utoipa::path(get, path = "/api/communities/{id}/similar-questions", operation_id = "similar_questions", tag = "search",
    params(("id" = Uuid, Path), SimilarParams),
    responses((status = 200, body = Vec<SimilarQuestion>), (status = 401, body = ApiError), (status = 404, body = ApiError), (status = 422, body = ApiError), (status = 429, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn similar(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<SimilarParams>,
) -> Result<Json<Vec<SimilarQuestion>>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    let _permit = s
        .search_gate
        .clone()
        .try_acquire_owned()
        .map_err(|_| AppError::Unavailable)?;
    ratelimit::check(&s, &format!("search:user:{}", p.user_id), s.limits.search).await?;
    Ok(Json(
        services::search::similar_questions(&s.db, p.user_id, id, &q.title).await?,
    ))
}
