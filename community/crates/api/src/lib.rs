//! community-api: router, middleware, identity (SSO + session).
pub mod answers;
pub mod attachments;
pub mod avatars;
pub mod chat;
pub mod comments;
pub mod communities;
pub mod covers;
pub mod error;
pub mod feed;
pub mod forum;
pub mod middleware;
pub mod moderation;
pub mod notify;
pub mod openapi;
pub mod ops;
pub mod qa;
pub mod ratelimit;
pub mod search;
pub mod session;
pub mod sso;
pub mod votes;
pub mod ws;
pub use lms_contract as lms;

use std::sync::Arc;

use axum::{
    Router,
    extract::State,
    routing::{get, post},
};
use store::Db;

#[derive(Clone)]
pub struct AppState {
    pub db: Db,
    pub lms: Arc<dyn lms::LmsClient>,
    /// URL trang authorize của LMS (SP-initiated).
    pub lms_authorize_url: String,
    /// Origin hợp lệ của Community, vd https://community.tuvnordvn.com
    pub allowed_origin: String,
    /// Đặt cờ Secure cho cookie (bắt buộc ở production; tắt chỉ khi test HTTP thuần).
    pub secure_cookies: bool,
    /// Chỉ bật khi đứng sau Caddy (tin X-Forwarded-For, phần tử cuối).
    pub trust_proxy: bool,
    pub limits: Limits,
    /// Số tìm kiếm/gợi ý đang chạy + đang chờ tối đa; vượt ⇒ 503 ngay (xem ADR-018).
    pub search_gate: Arc<tokio::sync::Semaphore>,
    /// Realtime trong tiến trình (ADR-004/020). `ws::dispatcher` và `ws::session_sweeper` phải được chạy cùng.
    pub hub: ws::ChatHub,
    pub uploads: attachments::Uploads,
    /// Kết nối WebSocket chưa xuất trình vé, theo IP: người chưa đăng nhập không chiếm được hết chỗ kết nối.
    pub ws_pending: ratelimit::PerKey<String>,
    pub metrics: Arc<ops::Metrics>,
}

/// (số lần, cửa sổ giây). Giá trị khởi điểm, chưa hiệu chỉnh bằng dữ liệu thực.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub create_content: (i32, i32),
    pub login_ip: (i32, i32),
    pub vote: (i32, i32),
    /// Gửi tin chat / mở topic chat.
    pub chat: (i32, i32),
    pub search: (i32, i32),
    /// Tải tệp lên.
    pub upload: (i32, i32),
    /// Mọi thao tác ghi (POST/PUT/PATCH/DELETE) của một người dùng, cộng dồn các endpoint.
    pub write: (i32, i32),
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            create_content: (10, 3600),
            login_ip: (30, 60),
            vote: (60, 60),
            chat: (30, 60),
            search: (60, 60),
            upload: (30, 600),
            write: (120, 60),
        }
    }
}

#[utoipa::path(get, path = "/healthz", operation_id = "healthz", tag = "ops", responses((status = 200, description = "ok")))]
pub async fn healthz() -> &'static str {
    "ok"
}

#[utoipa::path(get, path = "/readyz", operation_id = "readyz", tag = "ops", responses((status = 200, description = "ready"), (status = 503, body = error::ApiError)))]
pub async fn readyz(State(s): State<AppState>) -> Result<&'static str, error::AppError> {
    sqlx::query("SELECT 1")
        .execute(s.db.pool())
        .await
        .map_err(|_| error::AppError::Unavailable)?;
    Ok("ready")
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/healthz", get(healthz))
        .route("/readyz", get(readyz))
        .route("/auth/login", get(sso::login))
        .route("/auth/lms", get(sso::lms_home))
        .route("/auth/callback", get(sso::callback))
        .route("/api/me", get(session::me))
        .route("/api/me/avatar", axum::routing::put(avatars::set_mine))
        .route("/api/avatars", get(avatars::list))
        .route("/api/covers/{hash}", get(covers::get))
        .route("/api/communities", get(communities::list))
        .route("/api/communities/{id}", get(communities::get_one))
        .route(
            "/api/communities/{id}/questions",
            get(qa::list).post(qa::create),
        )
        .route(
            "/api/questions/{id}",
            get(qa::get_one).patch(qa::update).delete(qa::delete),
        )
        .route("/api/questions/{id}/revisions", get(qa::revisions))
        .route(
            "/api/questions/{id}/answers",
            get(answers::list).post(answers::create),
        )
        .route(
            "/api/questions/{id}/comments",
            get(comments::list_question).post(comments::create_question),
        )
        .route(
            "/api/answers/{id}",
            axum::routing::patch(answers::update).delete(answers::delete),
        )
        .route("/api/answers/{id}/revisions", get(answers::revisions))
        .route(
            "/api/answers/{id}/comments",
            get(comments::list_answer).post(comments::create_answer),
        )
        .route(
            "/api/comments/{id}",
            axum::routing::delete(comments::delete),
        )
        .route(
            "/api/questions/{id}/vote",
            axum::routing::put(votes::vote_question),
        )
        .route(
            "/api/answers/{id}/vote",
            axum::routing::put(votes::vote_answer),
        )
        .route("/api/questions/{id}/my-votes", get(votes::my_votes))
        .route(
            "/api/questions/{id}/accepted-answer",
            axum::routing::put(votes::accept).delete(votes::unaccept),
        )
        .route(
            "/api/communities/{id}/tags",
            get(votes::list_tags).post(votes::create_tag),
        )
        .route("/api/tags/{id}", axum::routing::delete(votes::delete_tag))
        .route(
            "/api/communities/{id}/categories",
            get(forum::list_categories).post(forum::create_category),
        )
        .route("/api/categories", get(forum::list_managed))
        .route(
            "/api/categories/{id}",
            axum::routing::patch(forum::update_category).delete(forum::delete_category),
        )
        .route("/api/feed", get(feed::list))
        .route("/api/feed/highlights", get(feed::highlights))
        .route("/api/communities/{id}/topics", get(forum::list_topics))
        .route("/api/categories/{id}/topics", post(forum::create_topic))
        .route(
            "/api/topics/{id}",
            get(forum::get_topic).patch(forum::moderate_topic),
        )
        .route(
            "/api/topics/{id}/posts",
            get(forum::list_posts).post(forum::create_post),
        )
        .route(
            "/api/topics/{id}/bookmark",
            axum::routing::put(forum::bookmark).delete(forum::unbookmark),
        )
        .route("/api/topics/{id}/my-state", get(forum::my_state))
        .route(
            "/api/posts/{id}",
            axum::routing::patch(forum::update_post).delete(forum::delete_post),
        )
        .route("/api/posts/{id}/revisions", get(forum::post_revisions))
        .route(
            "/api/posts/{id}/like",
            axum::routing::put(forum::like_post).delete(forum::unlike_post),
        )
        .route("/api/flags/{kind}/{id}", post(moderation::flag))
        .route("/api/moderation/{kind}/{id}", post(moderation::moderate))
        .route(
            "/api/communities/{id}/review-queue",
            get(moderation::review_queue),
        )
        .route("/api/review-items/{id}/resolve", post(moderation::resolve))
        .route(
            "/api/communities/{id}/sanctions",
            get(moderation::list_sanctions).post(moderation::create_sanction),
        )
        .route(
            "/api/sanctions/{id}/revoke",
            post(moderation::revoke_sanction),
        )
        .route("/api/communities/{id}/modlog", get(moderation::modlog))
        .route(
            "/api/communities/{id}/moderation-settings",
            get(moderation::get_settings).put(moderation::update_settings),
        )
        .route("/api/unread", get(notify::unread_by_community))
        .route("/api/notifications", get(notify::list))
        .route("/api/notifications/unread-count", get(notify::unread_count))
        .route("/api/notifications/read-all", post(notify::read_all))
        .route("/api/notifications/{id}/read", post(notify::mark_read))
        .route(
            "/api/watches/{kind}/{id}",
            get(notify::get_watch).put(notify::set_watch),
        )
        .route(
            "/api/communities/{id}/members/suggest",
            get(notify::suggest_members),
        )
        .route("/api/search", get(search::search))
        .route(
            "/api/communities/{id}/similar-questions",
            get(search::similar),
        )
        .route(
            "/api/communities/{id}/channels",
            get(chat::list_channels).post(chat::create_channel),
        )
        .route(
            "/api/channels/{id}",
            axum::routing::patch(chat::update_channel),
        )
        .route(
            "/api/channels/{id}/mute",
            axum::routing::put(chat::mute_channel),
        )
        .route(
            "/api/channels/{id}/chat-topics",
            get(chat::list_topics).post(chat::create_topic),
        )
        .route(
            "/api/chat-topics/{id}",
            get(chat::get_topic).patch(chat::update_topic),
        )
        .route(
            "/api/chat-topics/{id}/mute",
            axum::routing::put(chat::mute_topic),
        )
        .route(
            "/api/chat-topics/{id}/read",
            axum::routing::put(chat::mark_read),
        )
        .route(
            "/api/chat-topics/{id}/messages",
            get(chat::list_messages).post(chat::send_message),
        )
        .route(
            "/api/chat-messages/{uid}",
            axum::routing::patch(chat::edit_message).delete(chat::delete_message),
        )
        .route(
            "/api/chat-messages/{uid}/reactions/{emoji}",
            axum::routing::put(chat::add_reaction).delete(chat::remove_reaction),
        )
        .route("/api/chat/unread-count", get(chat::unread))
        .route("/api/chat/inbox", get(chat::inbox))
        .route("/api/ws/ticket", post(ws::ticket))
        .route("/ws", get(ws::upgrade))
        .route("/api/logout", post(session::logout))
        .route("/api/attachments/scan", get(attachments::scan_states))
        .route(
            "/api/attachments/{id}",
            get(attachments::download).delete(attachments::delete),
        )
        .layer(tower_http::limit::RequestBodyLimitLayer::new(1024 * 1024))
        .layer(request_timeout(30))
        // Tải tệp lên: trần kích thước riêng (kiểm trong handler) và thời gian dài hơn cho mạng di động chậm.
        .merge(
            Router::new()
                .route(
                    "/api/communities/{id}/attachments",
                    post(attachments::upload),
                )
                .layer(request_timeout(120)),
        )
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            middleware::write_limit,
        ))
        .layer(axum::middleware::from_fn(
            middleware::require_session_cookie,
        ))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            middleware::origin_check,
        ))
        .layer(axum::middleware::from_fn(middleware::request_id))
        .layer(axum::middleware::from_fn(middleware::security_headers))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            ops::count_requests,
        ))
        .with_state(state)
}

fn request_timeout(secs: u64) -> tower_http::timeout::TimeoutLayer {
    tower_http::timeout::TimeoutLayer::with_status_code(
        axum::http::StatusCode::REQUEST_TIMEOUT,
        std::time::Duration::from_secs(secs),
    )
}
