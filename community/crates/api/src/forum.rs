use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use serde::Deserialize;
use services::{
    forum::{
        CategoryView, LikeResult, ManagedCommunity, PostPage, PostView, TopicPage, TopicState,
        TopicView,
    },
    qa::RevisionView,
};
use uuid::Uuid;

use crate::{
    AppState,
    error::{ApiError, AppError},
    qa::{DeleteBody, created_response, idempotency_key, rate_limit_create},
    session,
};

#[derive(Deserialize, utoipa::ToSchema)]
pub struct NewCategory {
    /// Bỏ trống thì máy chủ tự đặt.
    slug: Option<String>,
    name: String,
    parent_id: Option<Uuid>,
    /// everyone | experts | staff (mặc định everyone).
    posting: Option<String>,
}

/// Trường bỏ trống thì giữ nguyên.
#[derive(Deserialize, utoipa::ToSchema)]
pub struct EditCategory {
    name: Option<String>,
    /// everyone | experts | staff
    posting: Option<String>,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct NewTopic {
    title: String,
    body_md: String,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct NewPost {
    body_md: String,
    reply_to_post_number: Option<i32>,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct EditPost {
    body_md: String,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct ModerateTopic {
    pinned: Option<bool>,
    /// open | closed
    status: Option<String>,
    /// Bắt buộc (≥3 ký tự), ghi vào modlog.
    reason: Option<String>,
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct TopicListParams {
    category_id: Option<Uuid>,
    cursor: Option<String>,
    limit: Option<i64>,
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct PostListParams {
    /// post_number cuối của trang trước.
    after: Option<i32>,
    limit: Option<i64>,
}

#[utoipa::path(get, path = "/api/communities/{id}/categories", operation_id = "list_categories", tag = "forum",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<CategoryView>), (status = 401, body = ApiError), (status = 404, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list_categories(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<CategoryView>>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::forum::list_categories(&s.db, p.user_id, id).await?,
    ))
}

#[utoipa::path(post, path = "/api/communities/{id}/categories", operation_id = "create_category", tag = "forum",
    params(("id" = Uuid, Path)), request_body = NewCategory,
    responses((status = 201, body = CategoryView), (status = 401, body = ApiError), (status = 403, body = ApiError, description = "Chỉ admin community"),
              (status = 404, body = ApiError), (status = 409, body = ApiError), (status = 422, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn create_category(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<NewCategory>,
) -> Result<(StatusCode, Json<CategoryView>), AppError> {
    let p = session::authenticate(&s, &headers).await?;
    let v = services::forum::create_category(
        &s.db,
        p.user_id,
        id,
        b.slug.as_deref(),
        &b.name,
        b.parent_id,
        b.posting.as_deref().unwrap_or("everyone"),
    )
    .await?;
    Ok((StatusCode::CREATED, Json(v)))
}

#[utoipa::path(get, path = "/api/categories", operation_id = "list_managed_categories", tag = "forum",
    responses((status = 200, body = Vec<ManagedCommunity>, description = "Các cộng đồng người gọi là quản trị viên; rỗng nếu không có"), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list_managed(
    State(s): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<ManagedCommunity>>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(services::forum::list_managed(&s.db, p.user_id).await?))
}

#[utoipa::path(patch, path = "/api/categories/{id}", operation_id = "update_category", tag = "forum",
    params(("id" = Uuid, Path)), request_body = EditCategory,
    responses((status = 200, body = CategoryView), (status = 401, body = ApiError), (status = 403, body = ApiError, description = "Chỉ admin community"),
              (status = 404, body = ApiError), (status = 409, body = ApiError, description = "Trùng tên"), (status = 422, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn update_category(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<EditCategory>,
) -> Result<Json<CategoryView>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    let (name, posting) = (b.name.as_deref(), b.posting.as_deref());
    Ok(Json(
        services::forum::update_category(&s.db, p.user_id, id, name, posting).await?,
    ))
}

#[utoipa::path(delete, path = "/api/categories/{id}", operation_id = "delete_category", tag = "forum",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 401, body = ApiError), (status = 403, body = ApiError, description = "Chỉ admin community"),
              (status = 404, body = ApiError), (status = 409, body = ApiError, description = "Đã có bài, hoặc là chuyên mục cuối cùng")),
    security(("sessionCookie" = [])))]
pub async fn delete_category(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    services::forum::delete_category(&s.db, p.user_id, id).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/communities/{id}/topics", operation_id = "list_topics", tag = "forum",
    params(("id" = Uuid, Path), TopicListParams),
    responses((status = 200, body = TopicPage), (status = 401, body = ApiError), (status = 404, body = ApiError), (status = 422, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list_topics(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<TopicListParams>,
) -> Result<Json<TopicPage>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::forum::list_topics(
            &s.db,
            p.user_id,
            id,
            q.category_id,
            q.cursor.as_deref(),
            q.limit,
        )
        .await?,
    ))
}

#[utoipa::path(post, path = "/api/categories/{id}/topics", operation_id = "create_topic", tag = "forum",
    params(("id" = Uuid, Path), ("Idempotency-Key" = Option<String>, Header)), request_body = NewTopic,
    responses((status = 201, body = TopicView), (status = 200, body = TopicView, description = "Phát lại"), (status = 401, body = ApiError),
              (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 422, body = ApiError), (status = 429, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn create_topic(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<NewTopic>,
) -> Result<Response, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    rate_limit_create(&s, p.user_id).await?;
    let key = idempotency_key(&headers)?;
    Ok(created_response(
        services::forum::create_topic(&s.db, p.user_id, id, &b.title, &b.body_md, key.as_deref())
            .await?,
    ))
}

#[utoipa::path(get, path = "/api/topics/{id}", operation_id = "get_topic", tag = "forum",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = TopicView), (status = 401, body = ApiError), (status = 404, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn get_topic(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<TopicView>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::forum::get_topic(&s.db, p.user_id, id).await?,
    ))
}

#[utoipa::path(patch, path = "/api/topics/{id}", operation_id = "moderate_topic", tag = "forum",
    params(("id" = Uuid, Path)), request_body = ModerateTopic,
    responses((status = 200, body = TopicView), (status = 401, body = ApiError), (status = 403, body = ApiError), (status = 404, body = ApiError),
              (status = 409, body = ApiError), (status = 422, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn moderate_topic(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<ModerateTopic>,
) -> Result<Json<TopicView>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::forum::moderate_topic(
            &s.db,
            p.user_id,
            id,
            b.pinned,
            b.status.as_deref(),
            b.reason.as_deref(),
        )
        .await?,
    ))
}

#[utoipa::path(get, path = "/api/topics/{id}/posts", operation_id = "list_posts", tag = "forum",
    params(("id" = Uuid, Path), PostListParams),
    responses((status = 200, body = PostPage), (status = 401, body = ApiError), (status = 404, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list_posts(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<PostListParams>,
) -> Result<Json<PostPage>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::forum::list_posts(&s.db, p.user_id, id, q.after, q.limit).await?,
    ))
}

#[utoipa::path(post, path = "/api/topics/{id}/posts", operation_id = "create_post", tag = "forum",
    params(("id" = Uuid, Path), ("Idempotency-Key" = Option<String>, Header)), request_body = NewPost,
    responses((status = 201, body = PostView), (status = 200, body = PostView, description = "Phát lại"), (status = 401, body = ApiError),
              (status = 403, body = ApiError, description = "Topic đã đóng (trừ staff) hoặc tài khoản bị hạn chế"), (status = 404, body = ApiError),
              (status = 409, body = ApiError), (status = 422, body = ApiError), (status = 429, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn create_post(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<NewPost>,
) -> Result<Response, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    rate_limit_create(&s, p.user_id).await?;
    let key = idempotency_key(&headers)?;
    Ok(created_response(
        services::forum::create_post(
            &s.db,
            p.user_id,
            id,
            &b.body_md,
            b.reply_to_post_number,
            key.as_deref(),
        )
        .await?,
    ))
}

#[utoipa::path(patch, path = "/api/posts/{id}", operation_id = "update_post", tag = "forum",
    params(("id" = Uuid, Path)), request_body = EditPost,
    responses((status = 200, body = PostView), (status = 401, body = ApiError), (status = 403, body = ApiError), (status = 404, body = ApiError),
              (status = 409, body = ApiError), (status = 422, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn update_post(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<EditPost>,
) -> Result<Json<PostView>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::forum::update_post(&s.db, p.user_id, id, &b.body_md).await?,
    ))
}

#[utoipa::path(delete, path = "/api/posts/{id}", operation_id = "delete_post", tag = "forum",
    params(("id" = Uuid, Path)), request_body(content = Option<DeleteBody>),
    responses((status = 204), (status = 401, body = ApiError), (status = 403, body = ApiError), (status = 404, body = ApiError),
              (status = 409, body = ApiError), (status = 422, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn delete_post(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    body: Option<Json<DeleteBody>>,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    services::forum::delete_post(
        &s.db,
        p.user_id,
        id,
        body.and_then(|b| b.0.reason).as_deref(),
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/posts/{id}/revisions", operation_id = "post_revisions", tag = "forum",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<RevisionView>), (status = 401, body = ApiError), (status = 404, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn post_revisions(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<RevisionView>>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::forum::post_revisions(&s.db, p.user_id, id).await?,
    ))
}

async fn like(
    s: AppState,
    headers: HeaderMap,
    id: Uuid,
    on: bool,
) -> Result<Json<LikeResult>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    crate::ratelimit::check(&s, &format!("vote:user:{}", p.user_id), s.limits.vote).await?;
    Ok(Json(
        services::forum::set_like(&s.db, p.user_id, id, on).await?,
    ))
}

#[utoipa::path(put, path = "/api/posts/{id}/like", operation_id = "like_post", tag = "forum",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = LikeResult), (status = 401, body = ApiError), (status = 403, body = ApiError, description = "Tự like, chỉ đọc, bài không còn hiển thị"),
              (status = 404, body = ApiError), (status = 429, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn like_post(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<LikeResult>, AppError> {
    like(s, headers, id, true).await
}

#[utoipa::path(delete, path = "/api/posts/{id}/like", operation_id = "unlike_post", tag = "forum",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = LikeResult), (status = 401, body = ApiError), (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 429, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn unlike_post(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<LikeResult>, AppError> {
    like(s, headers, id, false).await
}

#[utoipa::path(put, path = "/api/topics/{id}/bookmark", operation_id = "bookmark_topic", tag = "forum",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 401, body = ApiError), (status = 404, body = ApiError)), security(("sessionCookie" = [])))]
pub async fn bookmark(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    services::forum::set_bookmark(&s.db, p.user_id, id, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(delete, path = "/api/topics/{id}/bookmark", operation_id = "unbookmark_topic", tag = "forum",
    params(("id" = Uuid, Path)),
    responses((status = 204), (status = 401, body = ApiError), (status = 404, body = ApiError)), security(("sessionCookie" = [])))]
pub async fn unbookmark(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    services::forum::set_bookmark(&s.db, p.user_id, id, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/topics/{id}/my-state", operation_id = "topic_state", tag = "forum",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = TopicState), (status = 401, body = ApiError), (status = 404, body = ApiError)), security(("sessionCookie" = [])))]
pub async fn my_state(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<TopicState>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        services::forum::topic_state(&s.db, p.user_id, id).await?,
    ))
}
