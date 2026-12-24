//! Ảnh bìa khóa học (ADR-030): chép định kỳ từ LMS trong cùng máy rồi phục vụ từ tên miền Community.
//! Chỉ gọi hai địa chỉ công khai của LMS, không gửi cookie hay thông tin người dùng. LMS lỗi thì giữ ảnh đang có.
use std::time::Duration;

use axum::{
    body::Body,
    extract::{Path, State},
    http::{HeaderMap, HeaderName, HeaderValue, Request, StatusCode, Uri, header},
    response::{IntoResponse, Response},
};
use http_body_util::{BodyExt, Limited};
use serde_json::Value;
use services::{
    cover::{self, MAX_COVER},
    media,
};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{AppState, attachments::Uploads, error::AppError, session::authenticate};

const EVERY: Duration = Duration::from_secs(300);
/// Không đọc được danh sách (ví dụ máy vừa khởi động, LMS chưa lên) thì thử lại sớm hơn.
const RETRY: Duration = Duration::from_secs(30);
const TIMEOUT: Duration = Duration::from_secs(10);
const MAX_LIST: usize = 8 * 1024 * 1024;
const MAX_COURSES: usize = 1_000;

type Fail = Box<dyn std::error::Error + Send + Sync>;

/// Địa chỉ gốc của LMS, chỉ nhận `http://127.0.0.1[:cổng]`.
#[derive(Clone, Debug)]
pub struct Lms {
    port: u16,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub published: usize,
    pub saved: usize,
    pub removed: usize,
    pub failed: usize,
}

impl Lms {
    pub fn new(url: &str) -> Result<Self, String> {
        let bad = || "LMS_HTTP_URL phải là http://127.0.0.1:<cổng>".to_string();
        let u: Uri = url.parse().map_err(|_| bad())?;
        let plain = u.authority().is_some_and(|a| !a.as_str().contains('@'))
            && u.path() == "/"
            && u.query().is_none();
        if u.scheme_str() != Some("http") || u.host() != Some("127.0.0.1") || !plain {
            return Err(bad());
        }
        Ok(Self {
            port: u.port_u16().unwrap_or(80),
        })
    }

    /// Mọi mã khác 200, kể cả chuyển hướng, đều là lỗi.
    async fn get(&self, path: &str, max: usize) -> Result<Vec<u8>, Fail> {
        tokio::time::timeout(TIMEOUT, async {
            let io = tokio::net::TcpStream::connect(("127.0.0.1", self.port)).await?;
            let (mut tx, conn) =
                hyper::client::conn::http1::handshake(hyper_util::rt::TokioIo::new(io)).await?;
            let conn = tokio::spawn(conn);
            let r = Request::get(path)
                .header(header::HOST, format!("127.0.0.1:{}", self.port))
                .body(Body::empty())?;
            let out = async {
                let r = tx.send_request(r).await?;
                if r.status() != StatusCode::OK {
                    return Err(format!("LMS trả {}", r.status()).into());
                }
                Ok(Limited::new(r.into_body(), max)
                    .collect()
                    .await?
                    .to_bytes()
                    .to_vec())
            }
            .await;
            conn.abort();
            out
        })
        .await?
    }

    /// Một lượt chép. Err = không lấy được danh sách (không đổi gì). Khóa không còn trong danh sách thì giữ ảnh đang có.
    pub async fn sync(&self, pool: &PgPool, uploads: &Uploads) -> Result<Report, Fail> {
        let list: Value =
            serde_json::from_slice(&self.get("/api/v1/pages/courses", MAX_LIST).await?)?;
        let list = list
            .get("published")
            .and_then(Value::as_array)
            .ok_or("danh sách khóa học không có mảng \"published\"")?;
        let known = cover::known(pool).await?;
        let mut r = Report {
            published: list.len(),
            ..Default::default()
        };
        for c in list.iter().take(MAX_COURSES) {
            let Some(id) = c
                .get("id")
                .and_then(Value::as_str)
                .filter(|x| (1..=200).contains(&x.len()))
            else {
                r.failed += 1;
                continue;
            };
            let old = known.get(id).map(String::as_str);
            let thumbnail = c.get("thumbnail_path");
            // LMS nói rõ là không có ảnh. Thiếu hẳn trường này là chuyện khác: giữ nguyên.
            let none = thumbnail.is_some_and(|t| t.is_null() || t == "");
            let done = match thumbnail {
                _ if none && old.is_some() => {
                    cover::remove(pool, id).await.map_err(Fail::from).map(|()| {
                        r.removed += 1;
                    })
                }
                _ if none => Ok(()),
                Some(Value::String(p)) if thumbnail_ok(p) => {
                    self.one(pool, uploads, id, p, old).await.map(|new| {
                        r.saved += usize::from(new);
                    })
                }
                _ => Err("thumbnail_path thiếu hoặc sai dạng".into()),
            };
            if let Err(e) = done {
                r.failed += 1;
                tracing::warn!(course = id, error = %e, "không chép được ảnh bìa; giữ ảnh đang có");
            }
        }
        Ok(r)
    }

    /// true = ảnh mới. Tải lại ở mọi lượt để ảnh bị thay tại chỗ cũng được nhận ra; nội dung không đổi thì không ghi gì.
    async fn one(
        &self,
        pool: &PgPool,
        uploads: &Uploads,
        id: &str,
        path: &str,
        old: Option<&str>,
    ) -> Result<bool, Fail> {
        let url = format!("/storage/public/course-thumbnails/{path}");
        let bytes = self.get(&url, MAX_COVER).await?;
        if old == Some(cover::hash(&bytes).as_str()) {
            return Ok(false);
        }
        // Dùng chung lượt với ảnh tải lên: mỗi lúc chỉ giải mã một ảnh.
        let _turn = uploads.cpu.clone().acquire_owned().await?;
        let (mime, bytes) =
            tokio::task::spawn_blocking(move || media::cover_mime(&bytes).map(|m| (m, bytes)))
                .await??;
        cover::save(pool, id, mime, &bytes).await?;
        Ok(true)
    }
}

/// Đúng dạng `<uuid>/<uuid>.(webp|jpg|jpeg|png)`: không thể thành đường dẫn khác trên LMS.
fn thumbnail_ok(p: &str) -> bool {
    let id = |x: &str| x.len() == 36 && Uuid::try_parse(x).is_ok();
    p.split_once('/').is_some_and(|(dir, file)| {
        id(dir)
            && file.split_once('.').is_some_and(|(name, ext)| {
                id(name) && ["webp", "jpg", "jpeg", "png"].contains(&ext)
            })
    })
}

/// Chạy ngay khi khởi động rồi lặp lại; không bao giờ làm dừng API.
pub async fn run(lms: Lms, pool: PgPool, uploads: Uploads) {
    loop {
        let wait = match lms.sync(&pool, &uploads).await {
            Ok(r) => {
                if r.saved + r.removed + r.failed > 0 {
                    tracing::info!(?r, "ảnh bìa khóa học");
                }
                EVERY
            }
            Err(e) => {
                tracing::warn!(error = %e, "không đọc được danh sách khóa học; giữ ảnh bìa đang có");
                RETRY
            }
        };
        tokio::time::sleep(wait).await;
    }
}

#[utoipa::path(get, path = "/api/covers/{hash}", operation_id = "get_cover", tag = "communities",
    params(("hash" = String, Path, description = "Lấy từ `cover_url`; ảnh đổi thì địa chỉ đổi")),
    responses((status = 200, description = "Ảnh WebP, JPEG hoặc PNG", content_type = "image/*"), (status = 401, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError)),
    security(("sessionCookie" = [])))]
pub async fn get(
    State(s): State<AppState>,
    Path(hash): Path<String>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    authenticate(&s, &headers).await?;
    let (mime, bytes) = cover::get(s.db.pool(), &hash).await?;
    let mime = HeaderValue::from_str(&mime).map_err(|_| AppError::Internal)?;
    Ok((
        [
            (header::CONTENT_TYPE, mime),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=31536000, immutable"),
            ),
            // Dù trình duyệt có hiểu nhầm loại tệp thì cũng không chạy được mã trong đó.
            (
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'; sandbox"),
            ),
            (
                HeaderName::from_static("cross-origin-resource-policy"),
                HeaderValue::from_static("same-origin"),
            ),
        ],
        bytes,
    )
        .into_response())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_loopback_addresses() {
        assert_eq!(Lms::new("http://127.0.0.1:8080").unwrap().port, 8080);
        for bad in [
            "https://127.0.0.1",
            "http://localhost:8080",
            "http://lms.example",
            "http://127.0.0.1.evil.example",
            "http://a@127.0.0.1:8080",
            "http://127.0.0.1:8080/x",
            "127.0.0.1:8080",
            "",
        ] {
            assert!(Lms::new(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn thumbnail_paths() {
        let u = "0190a0b0-0000-7000-8000-000000000001";
        for ext in ["webp", "jpg", "jpeg", "png"] {
            assert!(thumbnail_ok(&format!("{u}/{u}.{ext}")));
        }
        for bad in [
            format!("{u}/{u}.svg"),
            format!("{u}/{u}.webp?x=1"),
            format!("{u}/{u}.webp/.."),
            format!("{u}/../{u}.webp"),
            format!("../{u}.webp"),
            format!("{u}/{u}"),
            format!("/{u}/{u}.webp"),
            format!("{u}/{}.webp", u.replace('-', "")),
            String::new(),
        ] {
            assert!(!thumbnail_ok(&bad), "{bad}");
        }
    }
}
