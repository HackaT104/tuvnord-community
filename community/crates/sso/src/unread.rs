//! Số thông báo và tin nhắn chưa đọc cho LMS (ADR-031). Chỉ trả một con số; không tạo phiên, không ghi gì vào Community.
use std::{sync::Arc, time::Duration};

use axum::{
    Json,
    extract::State,
    http::HeaderMap,
    response::{IntoResponse, Response},
};

use crate::{
    Sso, Who,
    avatar::{Fail, Kind, foreign, private},
};

/// Trang LMS chờ câu trả lời này; quá hạn thì trả 503 và LMS chỉ hiện liên kết.
const TIMEOUT: Duration = Duration::from_secs(1);

impl Sso {
    async fn unread(&self, h: &HeaderMap) -> Result<i64, Fail> {
        if foreign(h) {
            return Err(Fail::Foreign);
        }
        let user = match self.who(h).await {
            Ok(Who::User(u)) => u,
            Ok(Who::Anonymous | Who::Locked) => return Err(Fail::Anonymous),
            Err(e) => {
                tracing::error!(error = %e, "số chưa đọc: không hỏi được LMS phiên này là ai");
                return Err(Fail::Unavailable);
            }
        };
        if !self.limiter.allow(user, Kind::Unread) {
            return Err(Fail::TooFast);
        }
        // Chưa được mở Community thì không có gì để đọc.
        if !self.cfg.mode.allows(user) {
            return Ok(0);
        }
        let Some(pool) = &self.cfg.avatars else {
            tracing::error!("chưa có AVATAR_DATABASE_URL; chạy deploy/scripts/enable-avatar.sh");
            return Err(Fail::Unavailable);
        };
        sqlx::query_scalar("SELECT lms_unread($1)")
            .bind(user)
            .fetch_one(pool)
            .await
            .map_err(|e| {
                tracing::error!(error = %e, "số chưa đọc: database Community lỗi");
                Fail::Unavailable
            })
    }
}

pub(crate) async fn get(State(s): State<Arc<Sso>>, h: HeaderMap) -> Response {
    let r = tokio::time::timeout(TIMEOUT, s.unread(&h))
        .await
        .unwrap_or_else(|_| {
            tracing::warn!("số chưa đọc: quá 1 giây");
            Err(Fail::Unavailable)
        });
    private(
        r.map(|n| Json(serde_json::json!({ "unread": n })))
            .into_response(),
    )
}
