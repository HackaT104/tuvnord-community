use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use services::{
    notify::{MemberHit, NotificationPage, WatchKind},
    unread::CommunityUnread,
};
use uuid::Uuid;

use crate::{
    AppState,
    error::{ApiError, AppError},
    ratelimit, session,
};

#[derive(Deserialize, utoipa::IntoParams)]
pub struct ListParams {
    /// true = chỉ chưa đọc.
    unread: Option<bool>,
    /// Cursor: lấy thông báo có id nhỏ hơn giá trị này (dùng `next_before`).
    before: Option<i64>,
    /// Mặc định 20, tối đa 50.
    limit: Option<i64>,
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct SuggestParams {
    /// 2–40 ký tự; khớp đầu tên hoặc đầu một từ trong tên (không phân biệt dấu/hoa thường).
    q: String,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct WatchBody {
    /// muted | regular | watching (regular = mặc định, xóa thiết lập).
    level: String,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct WatchState {
    pub level: String,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct UnreadCount {
    pub unread_count: i64,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct ReadAllResult {
    pub updated: u64,
}

#[utoipa::path(get, path = "/api/notifications", operation_id = "list_notifications", tag = "notifications", params(ListParams),
    responses((status = 200, body = NotificationPage), (status = 401, body = ApiError)), security(("sessionCookie" = [])))]
pub async fn list(
    State(s): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<ListParams>,
) -> Result<Json<NotificationPage>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::notify::list(
            &s.db,
            p.user_id,
            q.unread.unwrap_or(false),
            q.before,
            q.limit.unwrap_or(20),
        )
        .await?,
    ))
}

#[utoipa::path(get, path = "/api/notifications/unread-count", operation_id = "unread_count", tag = "notifications",
    responses((status = 200, body = UnreadCount), (status = 401, body = ApiError)), security(("sessionCookie" = [])))]
pub async fn unread_count(
    State(s): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<UnreadCount>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(UnreadCount {
        unread_count: services::notify::unread_count(&s.db, p.user_id).await?,
    }))
}

/// Thông báo và tin nhắn chưa đọc của từng cộng đồng; cộng đồng không có gì mới thì không có trong danh sách.
#[utoipa::path(get, path = "/api/unread", operation_id = "unread_by_community", tag = "notifications",
    responses((status = 200, body = Vec<CommunityUnread>), (status = 401, body = ApiError)), security(("sessionCookie" = [])))]
pub async fn unread_by_community(
    State(s): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<CommunityUnread>>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::unread::by_community(&s.db, p.user_id).await?,
    ))
}

#[utoipa::path(post, path = "/api/notifications/{id}/read", operation_id = "mark_notification_read", tag = "notifications",
    params(("id" = i64, Path)), responses((status = 204), (status = 401, body = ApiError), (status = 404, body = ApiError)), security(("sessionCookie" = [])))]
pub async fn mark_read(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<i64>,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    services::notify::mark_read(&s.db, p.user_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/notifications/read-all", operation_id = "mark_all_notifications_read", tag = "notifications",
    responses((status = 200, body = ReadAllResult), (status = 401, body = ApiError)), security(("sessionCookie" = [])))]
pub async fn read_all(
    State(s): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ReadAllResult>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(ReadAllResult {
        updated: services::notify::mark_all_read(&s.db, p.user_id).await?,
    }))
}

fn kind(k: &str) -> Result<WatchKind, AppError> {
    WatchKind::parse(k).ok_or(AppError::from(services::qa::ServiceError::Invalid(
        "kind phải là community, question, topic hoặc tag",
    )))
}

#[utoipa::path(get, path = "/api/watches/{kind}/{id}", operation_id = "get_watch", tag = "notifications",
    params(("kind" = String, Path, description = "community | question | topic | tag"), ("id" = Uuid, Path)),
    responses((status = 200, body = WatchState), (status = 401, body = ApiError), (status = 404, body = ApiError), (status = 422, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn get_watch(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((k, id)): Path<(String, Uuid)>,
) -> Result<Json<WatchState>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(WatchState {
        level: services::notify::get_watch(&s.db, p.user_id, kind(&k)?, id).await?,
    }))
}

#[utoipa::path(put, path = "/api/watches/{kind}/{id}", operation_id = "set_watch", tag = "notifications",
    params(("kind" = String, Path, description = "community | question | topic | tag"), ("id" = Uuid, Path)), request_body = WatchBody,
    responses((status = 200, body = WatchState), (status = 401, body = ApiError), (status = 404, body = ApiError, description = "Đối tượng không tồn tại hoặc bạn không đọc được"),
              (status = 422, body = ApiError), (status = 429, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn set_watch(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((k, id)): Path<(String, Uuid)>,
    Json(b): Json<WatchBody>,
) -> Result<Json<WatchState>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    ratelimit::check(&s, &format!("vote:user:{}", p.user_id), s.limits.vote).await?;
    Ok(Json(WatchState {
        level: services::notify::set_watch(&s.db, p.user_id, kind(&k)?, id, &b.level).await?,
    }))
}

#[utoipa::path(get, path = "/api/communities/{id}/members/suggest", operation_id = "suggest_members", tag = "notifications",
    params(("id" = Uuid, Path), SuggestParams),
    responses((status = 200, body = Vec<MemberHit>), (status = 401, body = ApiError), (status = 404, body = ApiError), (status = 422, body = ApiError), (status = 429, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn suggest_members(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<SuggestParams>,
) -> Result<Json<Vec<MemberHit>>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    ratelimit::check(&s, &format!("search:user:{}", p.user_id), s.limits.search).await?;
    Ok(Json(
        services::notify::member_suggest(&s.db, p.user_id, id, &q.q).await?,
    ))
}
