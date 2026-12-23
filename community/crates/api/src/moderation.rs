use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use serde::Deserialize;
use services::{
    moderation::{Act, Kind, ModerationSettings, ModlogPage, ReviewQueue, SanctionView},
    qa::ServiceError,
};
use uuid::Uuid;

use crate::{
    AppState,
    error::{ApiError, AppError},
    ratelimit, session,
};

#[derive(Deserialize, utoipa::ToSchema)]
pub struct FlagBody {
    /// 3–500 ký tự.
    reason: String,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct ModerateBody {
    /// hide | remove | restore
    action: String,
    /// Bắt buộc, ≥ 3 ký tự; ghi vào modlog.
    reason: Option<String>,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct ResolveBody {
    /// flag: dismiss | remove. pre_moderation: approve | reject.
    action: String,
    reason: Option<String>,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct SanctionBody {
    user_id: Uuid,
    /// silence | suspend
    kind: String,
    reason: Option<String>,
    /// 1–8760; bỏ trống = không thời hạn.
    hours: Option<i64>,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct RevokeBody {
    reason: Option<String>,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct SettingsBody {
    pre_moderation: bool,
    /// Người dùng chưa có đủ N nội dung công khai thì phải chờ duyệt; 0 = tắt.
    newcomer_premod_posts: i32,
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct QueueParams {
    /// pending (mặc định) | approved | rejected | dismissed
    status: Option<String>,
    before: Option<i64>,
    limit: Option<i64>,
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct LogParams {
    before: Option<i64>,
    limit: Option<i64>,
}

fn kind(k: &str) -> Result<Kind, AppError> {
    Kind::parse(k).ok_or_else(|| {
        ServiceError::Invalid(
            "kind phải là question, answer, comment, topic, post hoặc chat_message",
        )
        .into()
    })
}

#[utoipa::path(post, path = "/api/flags/{kind}/{id}", operation_id = "flag_content", tag = "moderation",
    params(("kind" = String, Path, description = "question | answer | comment | topic | post | chat_message (id = uid)"), ("id" = Uuid, Path)), request_body = FlagBody,
    responses((status = 204, description = "Đã ghi nhận (idempotent theo người báo cáo)"), (status = 401, body = ApiError), (status = 403, body = ApiError, description = "Tự báo cáo bài của mình / chỉ-đọc / bị hạn chế"),
              (status = 404, body = ApiError), (status = 409, body = ApiError), (status = 422, body = ApiError), (status = 429, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn flag(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((k, id)): Path<(String, Uuid)>,
    Json(b): Json<FlagBody>,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    ratelimit::check(&s, &format!("vote:user:{}", p.user_id), s.limits.vote).await?;
    services::moderation::flag(&s.db, p.user_id, kind(&k)?, id, &b.reason).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/moderation/{kind}/{id}", operation_id = "moderate_content", tag = "moderation",
    params(("kind" = String, Path, description = "question | answer | comment | topic | post | chat_message (id = uid)"), ("id" = Uuid, Path)), request_body = ModerateBody,
    responses((status = 204), (status = 401, body = ApiError), (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 409, body = ApiError), (status = 422, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn moderate(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((k, id)): Path<(String, Uuid)>,
    Json(b): Json<ModerateBody>,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    let act = Act::parse(&b.action).ok_or(ServiceError::Invalid(
        "action phải là hide, remove hoặc restore",
    ))?;
    services::moderation::moderate(&s.db, p.user_id, kind(&k)?, id, act, b.reason.as_deref())
        .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/communities/{id}/review-queue", operation_id = "review_queue", tag = "moderation",
    params(("id" = Uuid, Path), QueueParams),
    responses((status = 200, body = ReviewQueue), (status = 401, body = ApiError), (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 422, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn review_queue(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<QueueParams>,
) -> Result<Json<ReviewQueue>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::moderation::review_queue(
            &s.db,
            p.user_id,
            id,
            q.status.as_deref(),
            q.before,
            q.limit.unwrap_or(20),
        )
        .await?,
    ))
}

#[utoipa::path(post, path = "/api/review-items/{id}/resolve", operation_id = "resolve_review_item", tag = "moderation",
    params(("id" = i64, Path)), request_body = ResolveBody,
    responses((status = 204), (status = 401, body = ApiError), (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 409, body = ApiError, description = "Đã được xử lý"), (status = 422, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn resolve(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(b): Json<ResolveBody>,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    services::moderation::resolve(&s.db, p.user_id, id, &b.action, b.reason.as_deref()).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/communities/{id}/sanctions", operation_id = "list_sanctions", tag = "moderation", params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<SanctionView>), (status = 401, body = ApiError), (status = 403, body = ApiError), (status = 404, body = ApiError)), security(("sessionCookie" = [])))]
pub async fn list_sanctions(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<SanctionView>>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::moderation::list_sanctions(&s.db, p.user_id, id).await?,
    ))
}

#[utoipa::path(post, path = "/api/communities/{id}/sanctions", operation_id = "create_sanction", tag = "moderation", params(("id" = Uuid, Path)), request_body = SanctionBody,
    responses((status = 201, body = SanctionView), (status = 401, body = ApiError), (status = 403, body = ApiError, description = "Không đủ cấp (không xử lý ngang cấp/cao hơn/chính mình)"),
              (status = 404, body = ApiError), (status = 422, body = ApiError)), security(("sessionCookie" = [])))]
pub async fn create_sanction(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<SanctionBody>,
) -> Result<(StatusCode, Json<SanctionView>), AppError> {
    let p = session::authenticate(&s, &headers).await?;
    let v = services::moderation::sanction(
        &s.db,
        p.user_id,
        id,
        b.user_id,
        &b.kind,
        b.reason.as_deref(),
        b.hours,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(v)))
}

#[utoipa::path(post, path = "/api/sanctions/{id}/revoke", operation_id = "revoke_sanction", tag = "moderation", params(("id" = i64, Path)), request_body = RevokeBody,
    responses((status = 204), (status = 401, body = ApiError), (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 409, body = ApiError), (status = 422, body = ApiError)), security(("sessionCookie" = [])))]
pub async fn revoke_sanction(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Json(b): Json<RevokeBody>,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    services::moderation::revoke_sanction(&s.db, p.user_id, id, b.reason.as_deref()).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/communities/{id}/modlog", operation_id = "modlog", tag = "moderation", params(("id" = Uuid, Path), LogParams),
    responses((status = 200, body = ModlogPage), (status = 401, body = ApiError), (status = 403, body = ApiError), (status = 404, body = ApiError)), security(("sessionCookie" = [])))]
pub async fn modlog(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<LogParams>,
) -> Result<Json<ModlogPage>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::moderation::modlog_list(&s.db, p.user_id, id, q.before, q.limit.unwrap_or(50))
            .await?,
    ))
}

#[utoipa::path(get, path = "/api/communities/{id}/moderation-settings", operation_id = "get_moderation_settings", tag = "moderation", params(("id" = Uuid, Path)),
    responses((status = 200, body = ModerationSettings), (status = 401, body = ApiError), (status = 403, body = ApiError), (status = 404, body = ApiError)), security(("sessionCookie" = [])))]
pub async fn get_settings(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<ModerationSettings>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::moderation::get_settings(&s.db, p.user_id, id).await?,
    ))
}

#[utoipa::path(put, path = "/api/communities/{id}/moderation-settings", operation_id = "update_moderation_settings", tag = "moderation", params(("id" = Uuid, Path)), request_body = SettingsBody,
    responses((status = 200, body = ModerationSettings), (status = 401, body = ApiError), (status = 403, body = ApiError, description = "Chỉ Admin"), (status = 404, body = ApiError), (status = 422, body = ApiError)), security(("sessionCookie" = [])))]
pub async fn update_settings(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<SettingsBody>,
) -> Result<Json<ModerationSettings>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::moderation::update_settings(
            &s.db,
            p.user_id,
            id,
            b.pre_moderation,
            b.newcomer_premod_posts,
        )
        .await?,
    ))
}
