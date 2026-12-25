//! Cầu đăng nhập: dùng phiên LMS có sẵn (cookie) để vào Community mà không sửa mã LMS.
//!
//! Chạy sau Caddy, ở vài đường dẫn cố định trên tên miền LMS (`/sso/authorize`, ảnh đại diện ở `avatar.rs`, số chưa đọc ở `unread.rs`) nên trình duyệt gửi kèm cookie phiên LMS.
//! Hỏi `GET /api/v1/me` của LMS xem phiên đó là ai (LMS tự kiểm hạn, thu hồi, khóa), rồi ghi mã dùng một lần vào
//! `community_export.sso_codes`. Không đọc mật khẩu, không đọc bảng phiên của LMS, không giữ hay ghi log cookie.
mod avatar;
mod unread;

use std::{collections::HashSet, sync::Arc, time::Duration};

use axum::{
    Router,
    body::Body,
    extract::{Query, State},
    http::{HeaderMap, HeaderValue, Request, StatusCode, Uri, header},
    response::{Html, IntoResponse, Response},
    routing::get,
};
use http_body_util::{BodyExt, Limited};
use lms_contract::code_hash;
use serde::Deserialize;
use sqlx::PgPool;
use tokio::sync::Semaphore;
use uuid::Uuid;

const ME_TIMEOUT: Duration = Duration::from_secs(5);
const ME_MAX_BYTES: usize = 1024 * 1024;
/// Số câu hỏi LMS cùng lúc. Trang LMS nào cũng hỏi ảnh đại diện nên phải có trần; quá thì chờ trong hạn 5 giây.
const ME_PARALLEL: usize = 32;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Mode {
    Off,
    Pilot(HashSet<Uuid>),
    All,
}

impl Mode {
    /// Giá trị lạ hoặc thiếu ⇒ `Off`; danh sách có id sai ⇒ lỗi, để không âm thầm bỏ sót người.
    pub fn parse(mode: &str, users: &str) -> Result<Self, String> {
        Ok(match mode {
            "all" => Self::All,
            "pilot" => Self::Pilot(
                users
                    .split(',')
                    .map(str::trim)
                    .filter(|x| !x.is_empty())
                    .map(|x| {
                        x.parse()
                            .map_err(|_| format!("SSO_PILOT_USERS có id sai: {x}"))
                    })
                    .collect::<Result<_, _>>()?,
            ),
            _ => Self::Off,
        })
    }
    fn allows(&self, id: Uuid) -> bool {
        match self {
            Self::Off => false,
            Self::Pilot(ids) => ids.contains(&id),
            Self::All => true,
        }
    }
}

pub struct Config {
    /// Role chỉ thêm/xóa được mã đăng nhập (deploy/lms/community_export.sql).
    pub pool: PgPool,
    /// Database Community, role `community_avatar`. None = ảnh đại diện và số chưa đọc trả 503, đăng nhập vẫn chạy.
    pub avatars: Option<PgPool>,
    /// `http://127.0.0.1:8080/api/v1/me`
    pub me_url: String,
    /// Vị trí id người dùng trong JSON trả về (RFC 6901), LMS hiện tại: `/user/profile/id`.
    pub me_id: String,
    pub cookie: String,
    pub login_url: String,
    pub callback: String,
    pub mode: Mode,
}

pub struct Sso {
    cfg: Config,
    me: Uri,
    /// Nơi bắt đầu lại từ đầu với state mới.
    restart: String,
    asking: Semaphore,
    limiter: avatar::Limiter,
}

enum Who {
    User(Uuid),
    Anonymous,
    /// LMS nhận ra phiên nhưng từ chối (403).
    Locked,
}

impl Sso {
    pub fn new(cfg: Config) -> Result<Self, String> {
        let local = |u: &str| u.starts_with("http://127.0.0.1");
        for (name, u) in [
            ("LMS_LOGIN_URL", &cfg.login_url),
            ("COMMUNITY_CALLBACK_URL", &cfg.callback),
        ] {
            // Hai địa chỉ này nằm trong HTML và header.
            if !(u.starts_with("https://") || local(u))
                || u.contains(|c: char| c.is_whitespace() || c.is_control() || "\"'<>&".contains(c))
            {
                return Err(format!("{name} phải là địa chỉ https hợp lệ"));
            }
        }
        // Cookie phiên LMS đi qua đây không mã hóa, nên chỉ được hỏi LMS trong cùng máy.
        let me: Uri = cfg
            .me_url
            .parse()
            .map_err(|e| format!("LMS_ME_URL không hợp lệ: {e}"))?;
        if me.scheme_str() != Some("http") || me.host() != Some("127.0.0.1") {
            return Err("LMS_ME_URL phải là http://127.0.0.1:…".into());
        }
        if !cfg.me_id.starts_with('/') {
            return Err("LMS_ME_ID_POINTER phải bắt đầu bằng /".into());
        }
        let origin = cfg
            .callback
            .splitn(4, '/')
            .take(3)
            .collect::<Vec<_>>()
            .join("/");
        Ok(Self {
            restart: format!("{origin}/auth/login"),
            me,
            cfg,
            asking: Semaphore::new(ME_PARALLEL),
            limiter: Default::default(),
        })
    }

    /// Err = không hỏi được LMS, kèm lý do để ghi log (không có cookie trong đó).
    async fn who(&self, h: &HeaderMap) -> Result<Who, String> {
        let Some(session) = cookie(h, &self.cfg.cookie) else {
            return Ok(Who::Anonymous);
        };
        let (status, body) = tokio::time::timeout(ME_TIMEOUT, async {
            let _slot = self.asking.acquire().await?;
            self.ask(h, session).await
        })
        .await
        .map_err(|_| "quá 5 giây")?
        .map_err(|e| e.to_string())?;
        match status {
            StatusCode::OK => {}
            StatusCode::UNAUTHORIZED => return Ok(Who::Anonymous),
            StatusCode::FORBIDDEN => return Ok(Who::Locked),
            s => return Err(format!("LMS trả {s}")),
        }
        let v: serde_json::Value =
            serde_json::from_slice(&body).map_err(|_| "LMS không trả JSON")?;
        // LMS thật trả 200 {"user":null} khi chưa đăng nhập hoặc phiên hết hiệu lực.
        // Chỉ xét trường ngoài cùng: {"user":{"profile":null}} vẫn là lỗi.
        if self.cfg.me_id[1..]
            .split_once('/')
            .is_some_and(|(top, _)| v.pointer(&format!("/{top}")).is_some_and(|x| x.is_null()))
        {
            return Ok(Who::Anonymous);
        }
        v.pointer(&self.cfg.me_id)
            .and_then(|x| x.as_str())
            .and_then(|x| x.parse().ok())
            .map(Who::User)
            .ok_or_else(|| {
                format!(
                    "không có id người dùng ở {}; kiểm LMS_ME_ID_POINTER",
                    self.cfg.me_id
                )
            })
    }

    async fn ask(
        &self,
        h: &HeaderMap,
        session: &str,
    ) -> Result<(StatusCode, Vec<u8>), Box<dyn std::error::Error + Send + Sync>> {
        let port = self.me.port_u16().unwrap_or(80);
        let io = tokio::net::TcpStream::connect(("127.0.0.1", port)).await?;
        let (mut tx, conn) =
            hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(io)).await?;
        let conn = tokio::spawn(conn);
        let mut r = Request::get(self.me.path_and_query().map_or("/", |p| p.as_str()))
            .header(header::ACCEPT, "application/json")
            // Chỉ cookie phiên, không chuyển cookie nào khác.
            .header(header::COOKIE, format!("{}={session}", self.cfg.cookie));
        for k in [
            "host",
            "user-agent",
            "x-forwarded-for",
            "x-forwarded-proto",
            "x-forwarded-host",
        ] {
            if let Some(v) = h.get(k) {
                r = r.header(k, v);
            }
        }
        if !h.contains_key("host") {
            r = r.header("host", "127.0.0.1");
        }
        let res = tx.send_request(r.body(Body::empty())?).await?;
        let status = res.status();
        let body = Limited::new(res.into_body(), ME_MAX_BYTES)
            .collect()
            .await?
            .to_bytes()
            .to_vec();
        conn.abort();
        Ok((status, body))
    }

    async fn issue(&self, user: Uuid, challenge: &str) -> Result<String, sqlx::Error> {
        let code = random();
        sqlx::query("DELETE FROM community_export.sso_codes WHERE expires_at < now()")
            .execute(&self.cfg.pool)
            .await?;
        sqlx::query("INSERT INTO community_export.sso_codes(code_hash, lms_user_id, challenge) VALUES ($1, $2, $3)")
            .bind(code_hash(&code))
            .bind(user)
            .bind(challenge)
            .execute(&self.cfg.pool)
            .await?;
        Ok(code)
    }
}

/// 48 ký tự chữ số ≈ 285 bit.
fn random() -> String {
    use rand::{Rng, distr::Alphanumeric};
    rand::rng()
        .sample_iter(&Alphanumeric)
        .take(48)
        .map(char::from)
        .collect()
}

fn cookie<'a>(h: &'a HeaderMap, name: &str) -> Option<&'a str> {
    h.get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|p| p.trim().split_once('='))
        .find(|(k, v)| *k == name && !v.is_empty())
        .map(|(_, v)| v)
}

#[derive(Deserialize)]
struct Start {
    #[serde(default)]
    state: String,
    #[serde(default)]
    challenge: String,
}

/// Giá trị do Community sinh; chặn mọi ký tự lạ nên an toàn trong địa chỉ chuyển hướng.
fn token_ok(s: &str) -> bool {
    (16..=200).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

fn page(st: StatusCode, title: &str, body: &str) -> Response {
    (
        st,
        Html(format!(
            r#"<!doctype html><html lang="vi"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>{title}</title>
<style>body{{font:17px/1.5 system-ui,sans-serif;color:#071333;background:#f8f7f5;margin:0;padding:12vh 20px}}main{{max-width:30rem;margin:auto;background:#fff;border:1px solid #d9dfe8;border-radius:12px;padding:28px}}h1{{font-size:24px;margin:0 0 8px}}a{{display:block;text-align:center;padding:12px;border-radius:8px;margin-top:12px;font-weight:600;color:#001fd2;border:1px solid #001fd2;text-decoration:none}}a.p{{background:#001fd2;color:#fff}}</style>
<main><h1>{title}</h1>{body}</main></html>"#
        )),
    )
        .into_response()
}

fn see_other(to: &str) -> Response {
    (StatusCode::SEE_OTHER, [(header::LOCATION, to)]).into_response()
}

async fn authorize(s: &Sso, q: &Start, h: &HeaderMap) -> Response {
    let again = format!(r#"<a href="{}">Thử lại</a>"#, s.restart);
    if !token_ok(&q.state) || !token_ok(&q.challenge) {
        return page(
            StatusCode::BAD_REQUEST,
            "Địa chỉ không hợp lệ",
            &again.replace("Thử lại", "Vào Cộng đồng"),
        );
    }
    // Nội dung SCORM chạy trên cùng tên miền LMS: chỉ nhận chuyển trang thật, không nhận fetch, iframe hay ảnh.
    let odd = |k: &str, want: &str| h.get(k).is_some_and(|v| v != want);
    if odd("sec-fetch-mode", "navigate") || odd("sec-fetch-dest", "document") {
        return StatusCode::FORBIDDEN.into_response();
    }
    if s.cfg.mode == Mode::Off {
        return page(
            StatusCode::FORBIDDEN,
            "Cộng đồng chưa mở",
            "<p>Vui lòng quay lại sau.</p>",
        );
    }
    let busy = |st| {
        page(
            st,
            "Chưa vào được Cộng đồng",
            &format!("<p>Hệ thống đang bận. Hãy thử lại sau ít phút.</p>{again}"),
        )
    };
    let user = match s.who(h).await {
        Err(e) => {
            tracing::error!(error = %e, "không hỏi được LMS phiên này là ai");
            return busy(StatusCode::BAD_GATEWAY);
        }
        // Chưa có phiên LMS: sang thẳng trang đăng nhập LMS; quay lại Community là việc của trang đó (LMS_LOGIN_URL).
        Ok(Who::Anonymous | Who::Locked) => return see_other(&s.cfg.login_url),
        Ok(Who::User(u)) => u,
    };
    if !s.cfg.mode.allows(user) {
        return page(
            StatusCode::FORBIDDEN,
            "Cộng đồng đang mở thử",
            "<p>Tài khoản của bạn chưa nằm trong nhóm dùng thử.</p>",
        );
    }
    match s.issue(user, &q.challenge).await {
        Ok(code) => see_other(&format!("{}?code={code}&state={}", s.cfg.callback, q.state)),
        Err(e) => {
            tracing::error!(error = %e, "không ghi được mã đăng nhập");
            busy(StatusCode::SERVICE_UNAVAILABLE)
        }
    }
}

async fn handler(State(s): State<Arc<Sso>>, Query(q): Query<Start>, h: HeaderMap) -> Response {
    let mut r = authorize(&s, &q, &h).await;
    for (k, v) in [
        (header::CACHE_CONTROL, "no-store"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (
            header::CONTENT_SECURITY_POLICY,
            "default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
        ),
    ] {
        r.headers_mut().insert(k, HeaderValue::from_static(v));
    }
    r
}

pub fn router(s: Sso) -> Router {
    Router::new()
        .route("/sso/authorize", get(handler))
        .route("/sso/avatar", get(avatar::get).put(avatar::put))
        .route("/sso/avatars/{file}", get(avatar::image))
        .route("/sso/unread", get(unread::get))
        .route("/healthz", get(async || "ok"))
        .with_state(Arc::new(s))
}
