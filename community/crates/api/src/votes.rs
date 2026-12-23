use axum::{
    Json,
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use services::votes::{MyVotes, TagItem, VoteResult, VoteTarget};
use uuid::Uuid;

use crate::{AppState, error::AppError, ratelimit, session};

#[derive(Deserialize, utoipa::ToSchema)]
pub struct VoteBody {
    /// 1 = upvote, -1 = downvote (cần vai trò Expert trở lên), 0 = hủy vote.
    value: i16,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct AcceptBody {
    answer_id: Uuid,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct NewTag {
    /// a-z, 0-9, dấu gạch ngang; tối đa 35 ký tự.
    slug: String,
    name: String,
}

async fn vote(
    s: AppState,
    headers: HeaderMap,
    target: VoteTarget,
    value: i16,
) -> Result<Json<VoteResult>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    ratelimit::check(&s, &format!("vote:user:{}", p.user_id), s.limits.vote).await?;
    Ok(Json(
        services::votes::set_vote(&s.db, p.user_id, target, value).await?,
    ))
}

#[utoipa::path(put, path = "/api/questions/{id}/vote", operation_id = "vote_question", tag = "qa",
    params(("id" = Uuid, Path)), request_body = VoteBody,
    responses((status = 200, body = VoteResult), (status = 401, body = crate::error::ApiError), (status = 403, body = crate::error::ApiError, description = "Tự vote, không đủ quyền downvote, bài không còn mở, tài khoản bị hạn chế"),
              (status = 404, body = crate::error::ApiError), (status = 422, body = crate::error::ApiError), (status = 429, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn vote_question(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<VoteBody>,
) -> Result<Json<VoteResult>, AppError> {
    vote(s, headers, VoteTarget::Question(id), b.value).await
}

#[utoipa::path(put, path = "/api/answers/{id}/vote", operation_id = "vote_answer", tag = "qa",
    params(("id" = Uuid, Path)), request_body = VoteBody,
    responses((status = 200, body = VoteResult), (status = 401, body = crate::error::ApiError), (status = 403, body = crate::error::ApiError),
              (status = 404, body = crate::error::ApiError), (status = 422, body = crate::error::ApiError), (status = 429, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn vote_answer(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<VoteBody>,
) -> Result<Json<VoteResult>, AppError> {
    vote(s, headers, VoteTarget::Answer(id), b.value).await
}

#[utoipa::path(get, path = "/api/questions/{id}/my-votes", operation_id = "my_votes", tag = "qa",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = MyVotes), (status = 401, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn my_votes(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<MyVotes>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(services::votes::my_votes(&s.db, p.user_id, id).await?))
}

#[utoipa::path(put, path = "/api/questions/{id}/accepted-answer", operation_id = "accept_answer", tag = "qa",
    params(("id" = Uuid, Path)), request_body = AcceptBody,
    responses((status = 204), (status = 401, body = crate::error::ApiError), (status = 403, body = crate::error::ApiError),
              (status = 404, body = crate::error::ApiError, description = "Câu hỏi hoặc câu trả lời không tồn tại / không thuộc câu hỏi này")),
    security(("sessionCookie" = [])))]
pub async fn accept(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<AcceptBody>,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    services::votes::set_accepted(&s.db, p.user_id, id, Some(b.answer_id)).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, path = "/api/questions/{id}/accepted-answer", operation_id = "unaccept_answer", tag = "qa",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 401, body = crate::error::ApiError), (status = 403, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn unaccept(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    services::votes::set_accepted(&s.db, p.user_id, id, None).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/communities/{id}/tags", operation_id = "list_tags", tag = "qa",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<TagItem>), (status = 401, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list_tags(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<TagItem>>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::votes::list_tags(&s.db, p.user_id, id).await?,
    ))
}

#[utoipa::path(post, path = "/api/communities/{id}/tags", operation_id = "create_tag", tag = "qa",
    params(("id" = Uuid, Path)), request_body = NewTag,
    responses((status = 201, body = TagItem), (status = 401, body = crate::error::ApiError), (status = 403, body = crate::error::ApiError, description = "Chỉ admin của community"),
              (status = 404, body = crate::error::ApiError), (status = 409, body = crate::error::ApiError), (status = 422, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn create_tag(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<NewTag>,
) -> Result<(StatusCode, Json<TagItem>), AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok((
        StatusCode::CREATED,
        Json(services::votes::create_tag(&s.db, p.user_id, id, &b.slug, &b.name).await?),
    ))
}

#[utoipa::path(delete, path = "/api/tags/{id}", operation_id = "delete_tag", tag = "qa",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 401, body = crate::error::ApiError), (status = 403, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn delete_tag(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    services::votes::delete_tag(&s.db, p.user_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}
