//! Chat REST (Phase 4 T1). Realtime (WebSocket) ở T2 dùng chung service này.
use axum::{
    Json,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::Response,
};
use serde::{Deserialize, Serialize};
use services::chat::{
    self, ChannelView, ChatInboxItem, ChatMessagePage, ChatMessageView, ChatTopicPage,
    ChatTopicView, ReadState,
};
use uuid::Uuid;

use crate::{
    AppState,
    error::{ApiError, AppError},
    qa::{created_response, idempotency_key},
    ratelimit, session,
};

#[derive(Deserialize, utoipa::ToSchema)]
pub struct NewChannel {
    slug: String,
    name: String,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct EditChannel {
    name: Option<String>,
    archived: Option<bool>,
    /// Bắt buộc (≥ 3 ký tự) khi đổi `archived`; ghi vào modlog.
    reason: Option<String>,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct NewChatTopic {
    /// 1–120 ký tự.
    title: String,
    /// Tin nhắn đầu tiên, 1–8000 ký tự.
    body_md: String,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct EditChatTopic {
    title: Option<String>,
    resolved: Option<bool>,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct ChatBody {
    /// Markdown, 1–8000 ký tự.
    body_md: String,
}

#[derive(Deserialize, Serialize, utoipa::ToSchema)]
pub struct MuteState {
    muted: bool,
}

#[derive(Deserialize, utoipa::ToSchema)]
pub struct ReadBody {
    last_read_message_id: i64,
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct ChatUnread {
    /// Tối đa 100 (hiển thị "99+"); không gồm topic/kênh bị tắt tiếng.
    unread_count: i64,
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct ChatTopicParams {
    before: Option<i64>,
    limit: Option<i64>,
}

#[derive(Deserialize, utoipa::IntoParams)]
pub struct ChatMessageParams {
    /// Lấy tin cũ hơn id này. Bỏ trống cả hai ⇒ các tin mới nhất.
    before: Option<i64>,
    /// Lấy tin mới hơn id này (vd. `last_read_message_id` để mở tại tin chưa đọc đầu tiên).
    after: Option<i64>,
    /// 1–100, mặc định 50.
    limit: Option<i64>,
}

async fn rate_limit_chat(s: &AppState, user: Uuid) -> Result<(), AppError> {
    ratelimit::check(s, &format!("chat:user:{user}"), s.limits.chat).await
}

#[utoipa::path(get, path = "/api/communities/{id}/channels", operation_id = "list_channels", tag = "chat",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = Vec<ChannelView>), (status = 404, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list_channels(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<Vec<ChannelView>>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(chat::list_channels(&s.db, p.user_id, id).await?))
}

#[utoipa::path(post, path = "/api/communities/{id}/channels", operation_id = "create_channel", tag = "chat",
    params(("id" = Uuid, Path)), request_body = NewChannel,
    responses((status = 201, body = ChannelView), (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 409, body = ApiError), (status = 422, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn create_channel(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<NewChannel>,
) -> Result<(StatusCode, Json<ChannelView>), AppError> {
    let p = session::authenticate(&s, &headers).await?;
    let v = chat::create_channel(&s.db, p.user_id, id, &b.slug, &b.name).await?;
    Ok((StatusCode::CREATED, Json(v)))
}

#[utoipa::path(patch, path = "/api/channels/{id}", operation_id = "update_channel", tag = "chat",
    params(("id" = Uuid, Path)), request_body = EditChannel,
    responses((status = 200, body = ChannelView), (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 422, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn update_channel(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<EditChannel>,
) -> Result<Json<ChannelView>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        chat::update_channel(
            &s.db,
            p.user_id,
            id,
            b.name.as_deref(),
            b.archived,
            b.reason.as_deref(),
        )
        .await?,
    ))
}

#[utoipa::path(put, path = "/api/channels/{id}/mute", operation_id = "mute_channel", tag = "chat",
    params(("id" = Uuid, Path)), request_body = MuteState,
    responses((status = 200, body = MuteState), (status = 404, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn mute_channel(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<MuteState>,
) -> Result<Json<MuteState>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(MuteState {
        muted: chat::mute_channel(&s.db, p.user_id, id, b.muted).await?,
    }))
}

#[utoipa::path(get, path = "/api/channels/{id}/chat-topics", operation_id = "list_chat_topics", tag = "chat",
    params(("id" = Uuid, Path), ChatTopicParams),
    responses((status = 200, body = ChatTopicPage), (status = 404, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list_topics(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<ChatTopicParams>,
) -> Result<Json<ChatTopicPage>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        chat::list_topics(&s.db, p.user_id, id, q.before, q.limit).await?,
    ))
}

#[utoipa::path(post, path = "/api/channels/{id}/chat-topics", operation_id = "create_chat_topic", tag = "chat",
    params(("id" = Uuid, Path), ("Idempotency-Key" = Option<String>, Header)), request_body = NewChatTopic,
    responses((status = 201, body = ChatMessageView, description = "Tin nhắn đầu tiên (chứa topic_id)"), (status = 200, body = ChatMessageView, description = "Phát lại"), (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 409, body = ApiError), (status = 422, body = ApiError), (status = 429, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn create_topic(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<NewChatTopic>,
) -> Result<Response, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    rate_limit_chat(&s, p.user_id).await?;
    let key = idempotency_key(&headers)?;
    Ok(created_response(
        chat::create_topic(&s.db, p.user_id, id, &b.title, &b.body_md, key.as_deref()).await?,
    ))
}

#[utoipa::path(get, path = "/api/chat-topics/{id}", operation_id = "get_chat_topic", tag = "chat",
    params(("id" = Uuid, Path)),
    responses((status = 200, body = ChatTopicView), (status = 404, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn get_topic(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
) -> Result<Json<ChatTopicView>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(chat::get_topic(&s.db, p.user_id, id).await?))
}

#[utoipa::path(patch, path = "/api/chat-topics/{id}", operation_id = "update_chat_topic", tag = "chat",
    params(("id" = Uuid, Path)), request_body = EditChatTopic,
    responses((status = 200, body = ChatTopicView), (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 409, body = ApiError), (status = 422, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn update_topic(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<EditChatTopic>,
) -> Result<Json<ChatTopicView>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        chat::update_topic(&s.db, p.user_id, id, b.title.as_deref(), b.resolved).await?,
    ))
}

#[utoipa::path(put, path = "/api/chat-topics/{id}/mute", operation_id = "mute_chat_topic", tag = "chat",
    params(("id" = Uuid, Path)), request_body = MuteState,
    responses((status = 200, body = MuteState), (status = 404, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn mute_topic(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<MuteState>,
) -> Result<Json<MuteState>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(MuteState {
        muted: chat::mute_topic(&s.db, p.user_id, id, b.muted).await?,
    }))
}

#[utoipa::path(put, path = "/api/chat-topics/{id}/read", operation_id = "read_chat_topic", tag = "chat",
    params(("id" = Uuid, Path)), request_body = ReadBody,
    responses((status = 200, body = ReadState), (status = 404, body = ApiError), (status = 422, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn mark_read(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<ReadBody>,
) -> Result<Json<ReadState>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        chat::mark_read(&s.db, p.user_id, id, b.last_read_message_id).await?,
    ))
}

#[utoipa::path(get, path = "/api/chat-topics/{id}/messages", operation_id = "list_chat_messages", tag = "chat",
    params(("id" = Uuid, Path), ChatMessageParams),
    responses((status = 200, body = ChatMessagePage), (status = 404, body = ApiError), (status = 422, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn list_messages(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Query(q): Query<ChatMessageParams>,
) -> Result<Json<ChatMessagePage>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        chat::list_messages(&s.db, p.user_id, id, q.before, q.after, q.limit).await?,
    ))
}

#[utoipa::path(post, path = "/api/chat-topics/{id}/messages", operation_id = "send_chat_message", tag = "chat",
    params(("id" = Uuid, Path), ("Idempotency-Key" = Option<String>, Header)), request_body = ChatBody,
    responses((status = 201, body = ChatMessageView), (status = 200, body = ChatMessageView, description = "Phát lại"), (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 409, body = ApiError), (status = 422, body = ApiError), (status = 429, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn send_message(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<Uuid>,
    Json(b): Json<ChatBody>,
) -> Result<Response, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    rate_limit_chat(&s, p.user_id).await?;
    let key = idempotency_key(&headers)?;
    Ok(created_response(
        chat::send_message(&s.db, p.user_id, id, &b.body_md, key.as_deref()).await?,
    ))
}

#[utoipa::path(patch, path = "/api/chat-messages/{uid}", operation_id = "edit_chat_message", tag = "chat",
    params(("uid" = Uuid, Path)), request_body = ChatBody,
    responses((status = 200, body = ChatMessageView), (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 409, body = ApiError, description = "Quá 15 phút hoặc tin vừa thay đổi"), (status = 422, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn edit_message(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(uid): Path<Uuid>,
    Json(b): Json<ChatBody>,
) -> Result<Json<ChatMessageView>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(
        chat::edit_message(&s.db, p.user_id, uid, &b.body_md).await?,
    ))
}

#[utoipa::path(delete, path = "/api/chat-messages/{uid}", operation_id = "delete_chat_message", tag = "chat",
    params(("uid" = Uuid, Path)),
    responses((status = 204), (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 409, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn delete_message(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path(uid): Path<Uuid>,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    chat::delete_message(&s.db, p.user_id, uid).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/chat/unread-count", operation_id = "chat_unread", tag = "chat",
    responses((status = 200, body = ChatUnread), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn unread(
    State(s): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<ChatUnread>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(ChatUnread {
        unread_count: chat::unread_total(&s.db, p.user_id).await?,
    }))
}

/// Các cuộc trò chuyện còn tin chưa đọc ở mọi cộng đồng, rồi vài cuộc gần đây.
#[utoipa::path(get, path = "/api/chat/inbox", operation_id = "chat_inbox", tag = "chat",
    responses((status = 200, body = Vec<ChatInboxItem>), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn inbox(
    State(s): State<AppState>,
    headers: HeaderMap,
) -> Result<Json<Vec<ChatInboxItem>>, AppError> {
    let p = session::authenticate(&s, &headers).await?;
    Ok(Json(chat::inbox(&s.db, p.user_id).await?))
}

async fn set_reaction(
    s: &AppState,
    headers: &HeaderMap,
    uid: Uuid,
    emoji: &str,
    on: bool,
) -> Result<StatusCode, AppError> {
    let p = session::authenticate(s, headers).await?;
    ratelimit::check(s, &format!("vote:user:{}", p.user_id), s.limits.vote).await?;
    chat::react(&s.db, p.user_id, uid, emoji, on).await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(put, path = "/api/chat-messages/{uid}/reactions/{emoji}", operation_id = "add_reaction", tag = "chat",
    params(("uid" = Uuid, Path), ("emoji" = String, Path, description = "like | love | laugh | celebrate | thanks | eyes")),
    responses((status = 204, description = "Đã thả; gọi lặp lại không đổi kết quả"), (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 409, body = ApiError), (status = 422, body = ApiError), (status = 429, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn add_reaction(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((uid, emoji)): Path<(Uuid, String)>,
) -> Result<StatusCode, AppError> {
    set_reaction(&s, &headers, uid, &emoji, true).await
}

#[utoipa::path(delete, path = "/api/chat-messages/{uid}/reactions/{emoji}", operation_id = "remove_reaction", tag = "chat",
    params(("uid" = Uuid, Path), ("emoji" = String, Path, description = "like | love | laugh | celebrate | thanks | eyes")),
    responses((status = 204, description = "Đã bỏ; gọi lặp lại không đổi kết quả"), (status = 403, body = ApiError), (status = 404, body = ApiError), (status = 409, body = ApiError), (status = 422, body = ApiError), (status = 429, body = ApiError), (status = 401, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn remove_reaction(
    State(s): State<AppState>,
    headers: HeaderMap,
    Path((uid, emoji)): Path<(Uuid, String)>,
) -> Result<StatusCode, AppError> {
    set_reaction(&s, &headers, uid, &emoji, false).await
}
