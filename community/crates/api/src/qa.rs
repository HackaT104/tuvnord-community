use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde::Deserialize;
use services::qa::{QuestionPage, QuestionView, RevisionView};
use uuid::Uuid;

use crate::{AppState, error::AppError, ratelimit, session};

#[derive(Deserialize, utoipa::ToSchema)]
pub struct NewQuestion {
    title: String,
    body_md: String,
    /// Slug các tag của community (tối đa 5).
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct EditQuestion {
    title: Option<String>,
    body_md: Option<String>,
    /// Nếu có: thay toàn bộ tag.
    tags: Option<Vec<String>>,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct DeleteBody {
    /// Bắt buộc (≥3 ký tự) khi staff xóa nội dung của người khác; được ghi vào modlog.
    pub reason: Option<String>,
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct ListParams {
    cursor: Option<String>,
    limit: Option<i64>,
    /// Lọc theo slug tag.
    tag: Option<String>,
}

/// Đọc `Idempotency-Key` (8–128 ký tự).
pub fn idempotency_key(headers: &HeaderMap) -> Result<Option<String>, AppError> {
    match headers.get("idempotency-key") {
        None => Ok(None),
        Some(v) => {
            let k = v
                .to_str()
                .map_err(|_| AppError::BadRequest("Idempotency-Key không hợp lệ"))?;
            if !(8..=128).contains(&k.len()) {
                return Err(AppError::BadRequest("Idempotency-Key phải dài 8–128 ký tự"));
            }
            Ok(Some(k.to_string()))
        }
    }
}

/// 201 khi tạo mới, 200 + `Idempotent-Replayed: true` khi phát lại.
pub fn created_response(out: services::qa::Created) -> Response {
    let status = if out.replayed {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    let mut resp = (status, Json(out.view)).into_response();
    if out.replayed {
        resp.headers_mut().insert(
            "idempotent-replayed",
            axum::http::HeaderValue::from_static("true"),
        );
    }
    resp
}

pub async fn rate_limit_create(s: &AppState, user: Uuid) -> Result<(), AppError> {
    ratelimit::check(s, &format!("create:user:{user}"), s.limits.create_content).await
}

#[utoipa::path(get, path = "/api/communities/{id}/questions", operation_id = "list_questions", tag = "qa",
    params(("id" = Uuid, Path, description = "community id"), ListParams),
    responses((status = 200, body = QuestionPage), (status = 401, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError), (status = 422, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(community_id): Path<Uuid>,
    Query(q): Query<ListParams>,
) -> Result<Json<QuestionPage>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::qa::list_questions(
            &s.db,
            p.user_id,
            community_id,
            q.cursor.as_deref(),
            q.limit,
            q.tag.as_deref(),
        )
        .await?,
    ))
}

#[utoipa::path(post, path = "/api/communities/{id}/questions", operation_id = "create_question", tag = "qa",
    params(("id" = Uuid, Path, description = "community id"),
           ("Idempotency-Key" = Option<String>, Header, description = "8–128 ký tự; gửi lại cùng khóa trả về kết quả cũ (200, Idempotent-Replayed: true)")),
    request_body = NewQuestion,
    responses(
        (status = 201, body = QuestionView),
        (status = 200, body = QuestionView, description = "Phát lại phản hồi đã lưu"),
        (status = 400, body = crate::error::ApiError), (status = 401, body = crate::error::ApiError),
        (status = 403, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError),
        (status = 409, body = crate::error::ApiError), (status = 422, body = crate::error::ApiError),
        (status = 429, body = crate::error::ApiError, description = "Có header Retry-After")),
    security(("sessionCookie" = [])))]
pub async fn create(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(community_id): Path<Uuid>,
    Json(input): Json<NewQuestion>,
) -> Result<Response, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    rate_limit_create(&s, p.user_id).await?;
    let key = idempotency_key(&headers)?;
    let out = services::qa::create_question(
        &s.db,
        p.user_id,
        community_id,
        &input.title,
        &input.body_md,
        &input.tags,
        key.as_deref(),
    )
    .await?;
    Ok(created_response(out))
}

#[utoipa::path(get, path = "/api/questions/{id}", operation_id = "get_question", tag = "qa",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = QuestionView), (status = 401, body = crate::error::ApiError),
              (status = 404, body = crate::error::ApiError, description = "Không tồn tại hoặc không có quyền xem (gộp)")),
    security(("sessionCookie" = [])))]
pub async fn get_one(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<QuestionView>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::qa::get_question(&s.db, p.user_id, id).await?,
    ))
}

#[utoipa::path(patch, path = "/api/questions/{id}", operation_id = "update_question", tag = "qa",
    params(("id" = Uuid, Path)), request_body = EditQuestion,
    responses((status = 200, body = QuestionView), (status = 401, body = crate::error::ApiError), (status = 403, body = crate::error::ApiError),
              (status = 404, body = crate::error::ApiError), (status = 409, body = crate::error::ApiError), (status = 422, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn update(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(input): Json<EditQuestion>,
) -> Result<Json<QuestionView>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::qa::update_question(
            &s.db,
            p.user_id,
            id,
            input.title.as_deref(),
            input.body_md.as_deref(),
            input.tags.as_deref(),
        )
        .await?,
    ))
}

#[utoipa::path(delete, path = "/api/questions/{id}", operation_id = "delete_question", tag = "qa",
    params(("id" = Uuid, Path)), request_body(content = Option<DeleteBody>, description = "Tùy chọn; `reason` bắt buộc với staff"),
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
    let reason = body.and_then(|b| b.0.reason);
    services::qa::delete_question(&s.db, p.user_id, id, reason.as_deref()).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/questions/{id}/revisions", operation_id = "question_revisions", tag = "qa",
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
        services::qa::question_revisions(&s.db, p.user_id, id).await?,
    ))
}
