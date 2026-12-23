use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use serde::Deserialize;
use services::{answers::AnswerView, qa::RevisionView};
use uuid::Uuid;

use crate::{
    AppState,
    error::AppError,
    qa::{DeleteBody, created_response, idempotency_key, rate_limit_create},
    session,
};

#[derive(Deserialize, utoipa::ToSchema)]
pub struct NewAnswer {
    body_md: String,
}

#[utoipa::path(get, path = "/api/questions/{id}/answers", operation_id = "list_answers", tag = "qa",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<AnswerView>), (status = 401, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(qid): Path<Uuid>,
) -> Result<Json<Vec<AnswerView>>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::answers::list_answers(&s.db, p.user_id, qid).await?,
    ))
}

#[utoipa::path(post, path = "/api/questions/{id}/answers", operation_id = "create_answer", tag = "qa",
    params(("id" = Uuid, Path), ("Idempotency-Key" = Option<String>, Header)), request_body = NewAnswer,
    responses((status = 201, body = AnswerView), (status = 200, body = AnswerView, description = "Phát lại"),
              (status = 401, body = crate::error::ApiError), (status = 403, body = crate::error::ApiError, description = "Câu hỏi đã đóng hoặc tài khoản bị hạn chế"),
              (status = 404, body = crate::error::ApiError), (status = 422, body = crate::error::ApiError), (status = 429, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn create(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(qid): Path<Uuid>,
    Json(input): Json<NewAnswer>,
) -> Result<Response, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    rate_limit_create(&s, p.user_id).await?;
    let key = idempotency_key(&headers)?;
    Ok(created_response(
        services::answers::create_answer(&s.db, p.user_id, qid, &input.body_md, key.as_deref())
            .await?,
    ))
}

#[utoipa::path(patch, path = "/api/answers/{id}", operation_id = "update_answer", tag = "qa",
    params(("id" = Uuid, Path)), request_body = NewAnswer,
    responses((status = 200, body = AnswerView), (status = 401, body = crate::error::ApiError), (status = 403, body = crate::error::ApiError),
              (status = 404, body = crate::error::ApiError), (status = 409, body = crate::error::ApiError), (status = 422, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn update(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<NewAnswer>,
) -> Result<Json<AnswerView>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::answers::update_answer(&s.db, p.user_id, id, &input.body_md).await?,
    ))
}

#[utoipa::path(delete, path = "/api/answers/{id}", operation_id = "delete_answer", tag = "qa",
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
    services::answers::delete_answer(
        &s.db,
        p.user_id,
        id,
        body.and_then(|b| b.0.reason).as_deref(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/answers/{id}/revisions", operation_id = "answer_revisions", tag = "qa",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<RevisionView>), (status = 401, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn revisions(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<RevisionView>>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::answers::answer_revisions(&s.db, p.user_id, id).await?,
    ))
}
