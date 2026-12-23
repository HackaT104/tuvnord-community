use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use serde::Deserialize;
use services::comments::{CommentView, Parent};
use uuid::Uuid;

use crate::{
    AppState,
    error::AppError,
    qa::{DeleteBody, created_response, idempotency_key, rate_limit_create},
    session,
};

#[derive(Deserialize, utoipa::ToSchema)]
pub struct NewComment {
    /// Văn bản thuần 2–600 ký tự.
    body: String,
}

async fn list_for(
    s: &AppState,
    headers: &HeaderMap,
    parent: Parent,
) -> Result<Json<Vec<CommentView>>, AppError> {
    let p = session::authenticate(s, headers).await?;
    Ok(Json(
        services::comments::list_comments(&s.db, p.user_id, parent).await?,
    ))
}

async fn create_for(
    s: &AppState,
    headers: &HeaderMap,
    parent: Parent,
    body: &str,
) -> Result<Response, AppError> {
    let p = session::authenticate(s, headers).await?;
    rate_limit_create(s, p.user_id).await?;
    let key = idempotency_key(headers)?;
    Ok(created_response(
        services::comments::create_comment(&s.db, p.user_id, parent, body, key.as_deref()).await?,
    ))
}

#[utoipa::path(get, path = "/api/questions/{id}/comments", operation_id = "list_question_comments", tag = "qa",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<CommentView>), (status = 401, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list_question(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<CommentView>>, AppError> {
    list_for(&s, &headers, Parent::Question(id)).await
}

#[utoipa::path(get, path = "/api/answers/{id}/comments", operation_id = "list_answer_comments", tag = "qa",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<CommentView>), (status = 401, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list_answer(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<CommentView>>, AppError> {
    list_for(&s, &headers, Parent::Answer(id)).await
}

#[utoipa::path(post, path = "/api/questions/{id}/comments", operation_id = "create_question_comment", tag = "qa",
    params(("id" = Uuid, Path), ("Idempotency-Key" = Option<String>, Header)), request_body = NewComment,
    responses((status = 201, body = CommentView), (status = 200, body = CommentView, description = "Phát lại"),
              (status = 401, body = crate::error::ApiError), (status = 403, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError),
              (status = 422, body = crate::error::ApiError), (status = 429, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn create_question(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(i): Json<NewComment>,
) -> Result<Response, AppError> {
    create_for(&s, &headers, Parent::Question(id), &i.body).await
}

#[utoipa::path(post, path = "/api/answers/{id}/comments", operation_id = "create_answer_comment", tag = "qa",
    params(("id" = Uuid, Path), ("Idempotency-Key" = Option<String>, Header)), request_body = NewComment,
    responses((status = 201, body = CommentView), (status = 200, body = CommentView, description = "Phát lại"),
              (status = 401, body = crate::error::ApiError), (status = 403, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError),
              (status = 422, body = crate::error::ApiError), (status = 429, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn create_answer(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(i): Json<NewComment>,
) -> Result<Response, AppError> {
    create_for(&s, &headers, Parent::Answer(id), &i.body).await
}

#[utoipa::path(delete, path = "/api/comments/{id}", operation_id = "delete_comment", tag = "qa",
    params(("id" = Uuid, Path)), request_body(content = Option<DeleteBody>),
    responses((status = 204), (status = 401, body = crate::error::ApiError), (status = 403, body = crate::error::ApiError),
              (status = 404, body = crate::error::ApiError), (status = 409, body = crate::error::ApiError), (status = 422, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn delete(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    body: Option<Json<DeleteBody>>,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    services::comments::delete_comment(
        &s.db,
        p.user_id,
        id,
        body.and_then(|b| b.0.reason).as_deref(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}
