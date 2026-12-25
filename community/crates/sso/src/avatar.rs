//! Ảnh đại diện dùng chung (ADR-028): LMS đọc, đổi ảnh và tải 24 ảnh dựng sẵn ngay trên tên miền của nó.
//! Community là nơi lưu duy nhất; role database ở đây chỉ gọi được hai hàm `lms_avatar_get` và `lms_avatar_set`.
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, PoisonError},
    time::{Duration, Instant},
};

use axum::{
    Json,
    body::{Body, to_bytes},
    extract::{Path, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{Mode, Sso, Who};

macro_rules! images {
    ($($n:literal)*) => {
        [$(include_bytes!(concat!("../../../web/src/assets/avatars/avatar-", $n, ".webp")).as_slice()),*]
    };
}
/// Đúng các tệp giao diện Community dùng: ảnh số n nằm ở vị trí n - 1.
static IMAGES: [&[u8]; 24] = images!(
    "01" "02" "03" "04" "05" "06" "07" "08" "09" "10" "11" "12"
    "13" "14" "15" "16" "17" "18" "19" "20" "21" "22" "23" "24"
);

const WINDOW: Duration = Duration::from_secs(60);
const READS: u32 = 120;
const WRITES: u32 = 20;
const BODY_MAX: usize = 1024;
const BODY_TIMEOUT: Duration = Duration::from_secs(5);

/// Số lần của mỗi người trong phút này. Hết phút thì xóa cả bảng nên bộ nhớ không tăng mãi.
pub(crate) struct Limiter(Mutex<Window>);
type Window = (Instant, HashMap<(Uuid, Kind), u32>);

/// Mỗi loại đếm riêng: trang LMS hỏi số chưa đọc nhiều không làm hết lượt của ảnh đại diện.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Kind {
    Read,
    Write,
    Unread,
}

impl Default for Limiter {
    fn default() -> Self {
        Self(Mutex::new((Instant::now(), HashMap::new())))
    }
}

impl Limiter {
    pub(crate) fn allow(&self, user: Uuid, kind: Kind) -> bool {
        let mut g = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if g.0.elapsed() >= WINDOW {
            *g = (Instant::now(), HashMap::new());
        }
        let n = g.1.entry((user, kind)).or_default();
        *n += 1;
        *n <= if kind == Kind::Write { WRITES } else { READS }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Choice {
    /// Phải có mặt: thiếu trường là lỗi, không phải bỏ ảnh.
    #[serde(deserialize_with = "Option::deserialize")]
    avatar: Option<i16>,
}

pub(crate) enum Fail {
    Invalid,
    Anonymous,
    Foreign,
    Refused,
    TooFast,
    Unavailable,
}

impl IntoResponse for Fail {
    fn into_response(self) -> Response {
        let (st, code, message) = match self {
            Self::Invalid => (
                StatusCode::BAD_REQUEST,
                "bad_request",
                "Ảnh đại diện không hợp lệ",
            ),
            Self::Anonymous => (
                StatusCode::UNAUTHORIZED,
                "unauthenticated",
                "Cần đăng nhập LMS",
            ),
            Self::Foreign => (StatusCode::FORBIDDEN, "bad_origin", "Yêu cầu bị từ chối"),
            Self::Refused => (
                StatusCode::FORBIDDEN,
                "forbidden",
                "Tài khoản không dùng được Cộng đồng",
            ),
            Self::TooFast => (
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "Bạn thao tác quá nhanh, vui lòng thử lại sau",
            ),
            Self::Unavailable => (
                StatusCode::SERVICE_UNAVAILABLE,
                "unavailable",
                "Dịch vụ tạm thời không khả dụng",
            ),
        };
        let mut r = (
            st,
            Json(serde_json::json!({"code": code, "message": message})),
        )
            .into_response();
        if st == StatusCode::TOO_MANY_REQUESTS {
            r.headers_mut()
                .insert(header::RETRY_AFTER, HeaderValue::from_static("60"));
        }
        r
    }
}

impl Sso {
    /// Người đang đăng nhập LMS, đã qua SSO_MODE và giới hạn tần suất; kèm kết nối tới database Community.
    async fn avatar_user(&self, h: &HeaderMap, kind: Kind) -> Result<(Uuid, &PgPool), Fail> {
        if self.cfg.mode == Mode::Off {
            return Err(Fail::Refused);
        }
        let user = match self.who(h).await {
            Ok(Who::User(u)) => u,
            Ok(Who::Anonymous) => return Err(Fail::Anonymous),
            Ok(Who::Locked) => return Err(Fail::Refused),
            Err(e) => {
                tracing::error!(error = %e, "ảnh đại diện: không hỏi được LMS phiên này là ai");
                return Err(Fail::Unavailable);
            }
        };
        if !self.cfg.mode.allows(user) {
            return Err(Fail::Refused);
        }
        if !self.limiter.allow(user, kind) {
            return Err(Fail::TooFast);
        }
        let Some(pool) = &self.cfg.avatars else {
            tracing::error!("chưa có AVATAR_DATABASE_URL; chạy deploy/scripts/enable-avatar.sh");
            return Err(Fail::Unavailable);
        };
        Ok((user, pool))
    }

    async fn avatar_get(&self, h: &HeaderMap) -> Result<Json<Choice>, Fail> {
        if foreign(h) {
            return Err(Fail::Foreign);
        }
        let (user, pool) = self.avatar_user(h, Kind::Read).await?;
        let row: Option<(Option<i16>, bool)> =
            sqlx::query_as("SELECT avatar, locked FROM lms_avatar_get($1)")
                .bind(user)
                .fetch_optional(pool)
                .await
                .map_err(db_down)?;
        match row {
            Some((_, true)) => Err(Fail::Refused),
            Some((avatar, false)) => Ok(Json(Choice { avatar })),
            None => Ok(Json(Choice { avatar: None })),
        }
    }

    async fn avatar_put(&self, h: &HeaderMap, body: Body) -> Result<Json<Choice>, Fail> {
        // Thiếu header cũng từ chối. Cùng với application/json, trang khác không gửi được bằng form hay fetch.
        if h.get("sec-fetch-site").is_none_or(|v| v != "same-origin") {
            return Err(Fail::Foreign);
        }
        if !is_json(h) {
            return Err(Fail::Invalid);
        }
        let (user, pool) = self.avatar_user(h, Kind::Write).await?;
        let body = tokio::time::timeout(BODY_TIMEOUT, to_bytes(body, BODY_MAX))
            .await
            .map_err(|_| Fail::Invalid)?
            .map_err(|_| Fail::Invalid)?;
        let c: Choice = serde_json::from_slice(&body).map_err(|_| Fail::Invalid)?;
        if c.avatar
            .is_some_and(|a| usize::try_from(a).map_or(true, |a| !(1..=IMAGES.len()).contains(&a)))
        {
            return Err(Fail::Invalid);
        }
        let saved: bool = sqlx::query_scalar("SELECT lms_avatar_set($1, $2)")
            .bind(user)
            .bind(c.avatar)
            .fetch_one(pool)
            .await
            .map_err(db_down)?;
        if saved {
            Ok(Json(c))
        } else {
            Err(Fail::Refused)
        }
    }
}

/// Trang khác không đọc được câu trả lời, nhưng cũng không có lý do gì để hỏi. `none` = gõ thẳng địa chỉ.
pub(crate) fn foreign(h: &HeaderMap) -> bool {
    h.get("sec-fetch-site")
        .is_some_and(|v| v != "same-origin" && v != "none")
}

fn db_down(e: sqlx::Error) -> Fail {
    tracing::error!(error = %e, "ảnh đại diện: database Community lỗi");
    Fail::Unavailable
}

fn is_json(h: &HeaderMap) -> bool {
    h.get(header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .is_some_and(|v| v.trim().eq_ignore_ascii_case("application/json"))
}

pub(crate) async fn get(State(s): State<Arc<Sso>>, h: HeaderMap) -> Response {
    private(s.avatar_get(&h).await)
}

pub(crate) async fn put(State(s): State<Arc<Sso>>, h: HeaderMap, body: Body) -> Response {
    private(s.avatar_put(&h, body).await)
}

pub(crate) fn private(r: impl IntoResponse) -> Response {
    let mut r = r.into_response();
    let h = r.headers_mut();
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    r
}

/// `1.webp` … `24.webp`; mọi cách viết khác (`01.webp`, `+1.webp`) là 404.
pub(crate) async fn image(Path(file): Path<String>) -> Response {
    let Some(bytes) = (1..=IMAGES.len())
        .find(|n| file == format!("{n}.webp"))
        .map(|n| IMAGES[n - 1])
    else {
        return StatusCode::NOT_FOUND.into_response();
    };
    (
        [
            (header::CONTENT_TYPE, "image/webp"),
            (header::CACHE_CONTROL, "public, max-age=86400"),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        ],
        bytes,
    )
        .into_response()
}
