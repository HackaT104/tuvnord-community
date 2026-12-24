//! Tải lên, tải về và dọn tệp đính kèm. Tệp nằm ở `UPLOAD_DIR/<2 ký tự cuối của id>/<id>`: không có đuôi, không dùng tên
//! do người dùng đặt, chỉ đọc được qua API sau khi kiểm quyền.
use std::{
    path::{Path as FsPath, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::Duration,
};

use axum::{
    Json,
    body::Body,
    extract::{Path, Query, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use services::{
    attachments::{self as svc, AttachmentView},
    media::{self, MAX_UPLOAD},
};
use sqlx::PgPool;
use tokio::{io::AsyncWriteExt, sync::Semaphore};
use uuid::Uuid;

use crate::{AppState, error::AppError, ratelimit::PerKey, session::authenticate};

/// Hạn mức mỗi người, tính cả tệp đã xóa nhưng chưa dọn.
const USER_QUOTA: i64 = 200 * 1024 * 1024;

#[derive(Clone)]
pub struct Uploads {
    pub store: Option<Arc<Store>>,
    pub quota: i64,
    /// Số lượt tải lên đang nhận dữ liệu (mỗi lượt giữ tối đa 5 MB RAM).
    inflight: Arc<Semaphore>,
    /// Mỗi lúc chỉ xử lý một ảnh: ảnh 40 triệu điểm chiếm hơn 100 MB RAM khi giải mã.
    pub(crate) cpu: Arc<Semaphore>,
    /// Lượt tải lên cùng lúc của một người: gửi thật chậm nhiều tệp không được chặn người khác.
    pub per_user: PerKey<Uuid>,
}

impl Uploads {
    pub fn disabled() -> Self {
        Self {
            store: None,
            quota: USER_QUOTA,
            inflight: Arc::new(Semaphore::new(16)),
            cpu: Arc::new(Semaphore::new(1)),
            per_user: PerKey::new(3),
        }
    }
    pub async fn open(dir: PathBuf, max_total: u64) -> std::io::Result<Self> {
        Ok(Self {
            store: Some(Arc::new(Store::open(dir, max_total).await?)),
            ..Self::disabled()
        })
    }
}

pub struct Store {
    dir: PathBuf,
    /// Tổng dung lượng đang dùng và trần: Community dùng chung ổ đĩa với hệ thống khác, không được phép làm đầy ổ.
    used: AtomicU64,
    max_total: u64,
}

impl Store {
    async fn open(dir: PathBuf, max_total: u64) -> std::io::Result<Self> {
        tokio::fs::create_dir_all(&dir).await?;
        let used = files(&dir).await?.iter().map(|f| f.1).sum();
        Ok(Self {
            dir,
            used: AtomicU64::new(used),
            max_total,
        })
    }
    pub fn path(&self, id: Uuid) -> PathBuf {
        svc::path(&self.dir, id)
    }
    pub fn used(&self) -> u64 {
        self.used.load(Ordering::SeqCst)
    }
    pub fn max_total(&self) -> u64 {
        self.max_total
    }
    async fn write(&self, id: Uuid, data: &[u8]) -> std::io::Result<()> {
        let size = data.len() as u64;
        if self.used.fetch_add(size, Ordering::SeqCst) + size > self.max_total {
            self.used.fetch_sub(size, Ordering::SeqCst);
            return Err(std::io::Error::other(
                "hết dung lượng dành cho tệp đính kèm",
            ));
        }
        let path = self.path(id);
        let r = async {
            if let Some(p) = path.parent() {
                tokio::fs::create_dir_all(p).await?;
            }
            let mut f = tokio::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&path)
                .await?;
            f.write_all(data).await?;
            f.sync_all().await
        }
        .await;
        if r.is_err() {
            let _ = tokio::fs::remove_file(&path).await;
            self.used.fetch_sub(size, Ordering::SeqCst);
        }
        r
    }
    /// true = tệp không còn trên đĩa.
    async fn remove(&self, id: Uuid) -> bool {
        let path = self.path(id);
        let size = tokio::fs::metadata(&path).await.map_or(0, |m| m.len());
        match tokio::fs::remove_file(&path).await {
            Ok(()) => {
                self.used.fetch_sub(size, Ordering::SeqCst);
                true
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => true,
            Err(e) => {
                tracing::error!(error = %e, %id, "không xóa được tệp đính kèm");
                false
            }
        }
    }
}

/// (id, kích thước, tuổi) của mọi tệp theo đúng bố cục của `Store`; bỏ qua thứ khác.
async fn files(dir: &FsPath) -> std::io::Result<Vec<(Uuid, u64, Duration)>> {
    let mut out = Vec::new();
    let mut top = tokio::fs::read_dir(dir).await?;
    while let Some(d) = top.next_entry().await? {
        if d.file_name().len() != 2 || !d.file_type().await?.is_dir() {
            continue;
        }
        let mut sub = tokio::fs::read_dir(d.path()).await?;
        while let Some(f) = sub.next_entry().await? {
            let Some(id) = f.file_name().to_str().and_then(|n| n.parse().ok()) else {
                continue;
            };
            let Ok(m) = f.metadata().await else { continue };
            if m.is_file() {
                let age = m.modified().ok().and_then(|t| t.elapsed().ok());
                out.push((id, m.len(), age.unwrap_or_default()));
            }
        }
    }
    Ok(out)
}

#[derive(serde::Deserialize, utoipa::IntoParams)]
pub struct UploadQuery {
    /// Tên tệp gốc (chỉ để hiển thị; đuôi phải khớp nội dung).
    pub name: String,
}

#[utoipa::path(post, path = "/api/communities/{id}/attachments", operation_id = "upload_attachment", tag = "attachments",
    params(("id" = Uuid, Path), UploadQuery), request_body(content = Vec<u8>, content_type = "application/octet-stream"), security(("sessionCookie" = [])),
    responses((status = 201, body = AttachmentView), (status = 401, body = crate::error::ApiError), (status = 403, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError),
        (status = 409, body = crate::error::ApiError, description = "Hết hạn mức"), (status = 413, body = crate::error::ApiError), (status = 422, body = crate::error::ApiError),
        (status = 429, body = crate::error::ApiError), (status = 503, body = crate::error::ApiError)))]
pub async fn upload(
    State(s): State<AppState>,
    Path(community): Path<Uuid>,
    Query(q): Query<UploadQuery>,
    headers: HeaderMap,
    body: Body,
) -> Result<(StatusCode, Json<AttachmentView>), AppError> {
    let p = authenticate(&s, &headers).await?;
    let store = s.uploads.store.clone().ok_or(AppError::Unavailable)?;
    crate::ratelimit::check(&s, &format!("upload:user:{}", p.user_id), s.limits.upload).await?;
    svc::authorize_upload(&s.db, p.user_id, community).await?;
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|v| v.to_str().ok()?.parse::<usize>().ok());
    if declared.is_some_and(|n| n > MAX_UPLOAD) {
        return Err(AppError::TooLarge);
    }
    let _mine = s
        .uploads
        .per_user
        .enter(p.user_id)
        .ok_or(AppError::RateLimited {
            retry_after_secs: 10,
        })?;
    // Cả lớp cùng nộp ảnh một lúc: chờ tới lượt (chưa nhận dữ liệu nên chưa tốn RAM), quá 30 giây mới từ chối.
    let _slot = tokio::time::timeout(
        Duration::from_secs(30),
        s.uploads.inflight.clone().acquire_owned(),
    )
    .await
    .map_err(|_| AppError::Unavailable)?
    .map_err(|_| AppError::Unavailable)?;
    let bytes = axum::body::to_bytes(body, MAX_UPLOAD).await.map_err(|e| {
        // Vượt trần giữa chừng (client không khai Content-Length) khác với mất kết nối.
        if e.into_inner().to_string().contains("length limit") {
            AppError::TooLarge
        } else {
            AppError::BadRequest("Không nhận được tệp")
        }
    })?;
    let turn = s
        .uploads
        .cpu
        .clone()
        .acquire_owned()
        .await
        .map_err(|_| AppError::Unavailable)?;
    // `turn` đi vào trong: client ngắt giữa chừng thì ảnh đang xử lý vẫn giữ lượt cho tới khi xong.
    let media = tokio::task::spawn_blocking(move || {
        let _turn = turn;
        media::process(bytes.into(), &q.name)
    })
    .await
    .map_err(|e| {
        tracing::error!(error = %e, "xử lý tệp bị lỗi");
        AppError::Unprocessable("Tệp bị hỏng hoặc không đọc được")
    })??;

    // Tách thành task riêng: client ngắt kết nối không làm dở dang giữa ghi tệp và ghi bảng.
    let (db, quota) = (s.db.clone(), s.uploads.quota);
    tokio::spawn(async move {
        let id = Uuid::now_v7();
        if let Err(e) = store.write(id, &media.data).await {
            tracing::error!(error = %e, "không ghi được tệp đính kèm");
            return Err(AppError::Unavailable);
        }
        match svc::create(&db, p.user_id, community, id, &media, quota).await {
            Ok(v) => Ok((StatusCode::CREATED, Json(v))),
            Err(e) => {
                store.remove(id).await;
                Err(e.into())
            }
        }
    })
    .await
    .map_err(|_| AppError::Internal)?
}

#[utoipa::path(get, path = "/api/attachments/{id}", operation_id = "download_attachment", tag = "attachments", params(("id" = Uuid, Path)), security(("sessionCookie" = [])),
    responses((status = 200, description = "Nội dung tệp", content_type = "application/octet-stream"), (status = 304, description = "Bản trình duyệt đang giữ vẫn dùng được"),
        (status = 401, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError),
        (status = 409, body = crate::error::ApiError, description = "Đang chờ quét virus, hoặc đã bị chặn")))]
pub async fn download(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Response, AppError> {
    let p = authenticate(&s, &headers).await?;
    let store = s.uploads.store.clone().ok_or(AppError::Unavailable)?;
    let v = svc::authorize_download(&s.db, p.user_id, id).await?;
    // Nội dung của một id không bao giờ đổi nên id là ETag. Quyền đã được kiểm ở trên, kể cả khi trả 304.
    let etag = format!("\"{}\"", id.simple());
    let cached = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| h.split(',').any(|t| t.trim() == etag));
    let mut h = HeaderMap::new();
    let value = |v: &str| HeaderValue::from_str(v).map_err(|_| AppError::Internal);
    h.insert(header::ETAG, value(&etag)?);
    h.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    if cached {
        return Ok((StatusCode::NOT_MODIFIED, h).into_response());
    }
    let file = tokio::fs::File::open(store.path(id)).await.map_err(|e| {
        tracing::error!(error = %e, %id, "có trong bảng nhưng không đọc được tệp");
        AppError::NotFound
    })?;
    let len = file.metadata().await.map_err(|_| AppError::Internal)?.len();
    h.insert(header::CONTENT_TYPE, value(&v.mime)?);
    h.insert(header::CONTENT_LENGTH, len.into());
    h.insert(
        header::CONTENT_DISPOSITION,
        value(&disposition(v.kind == "image", &v.name))?,
    );
    // Dù trình duyệt có hiểu nhầm loại tệp thì cũng không chạy được mã trong đó.
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("default-src 'none'; sandbox"),
    );
    h.insert(
        HeaderName::from_static("cross-origin-resource-policy"),
        HeaderValue::from_static("same-origin"),
    );
    let body = Body::from_stream(tokio_util::io::ReaderStream::with_capacity(file, 64 * 1024));
    Ok((h, body).into_response())
}

#[derive(serde::Deserialize, utoipa::IntoParams)]
pub struct ScanQuery {
    /// Các id cách nhau bằng dấu phẩy, tối đa 50.
    pub ids: String,
}

#[utoipa::path(get, path = "/api/attachments/scan", operation_id = "attachment_scan_states", tag = "attachments", params(ScanQuery), security(("sessionCookie" = [])),
    responses((status = 200, body = Vec<svc::ScanState>, description = "Bỏ qua id không thấy được"), (status = 400, body = crate::error::ApiError), (status = 401, body = crate::error::ApiError)))]
pub async fn scan_states(
    State(s): State<AppState>,
    Query(q): Query<ScanQuery>,
    headers: HeaderMap,
) -> Result<Json<Vec<svc::ScanState>>, AppError> {
    let p = authenticate(&s, &headers).await?;
    let ids: Vec<Uuid> = q
        .ids
        .split(',')
        .take(51)
        .map(|x| x.parse())
        .collect::<Result<_, _>>()
        .map_err(|_| AppError::BadRequest("Mã tệp không hợp lệ"))?;
    if ids.len() > 50 {
        return Err(AppError::BadRequest("Tối đa 50 tệp mỗi lần"));
    }
    Ok(Json(svc::scan_states(&s.db, p.user_id, &ids).await?))
}

/// RFC 6266: tên ASCII dự phòng + tên đầy đủ mã hóa phần trăm.
fn disposition(inline: bool, name: &str) -> String {
    let plain: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "-_. ".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let mut full = String::new();
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.".contains(&b) {
            full.push(b as char);
        } else {
            full.push_str(&format!("%{b:02X}"));
        }
    }
    let how = if inline { "inline" } else { "attachment" };
    format!("{how}; filename=\"{plain}\"; filename*=UTF-8''{full}")
}

#[utoipa::path(delete, path = "/api/attachments/{id}", operation_id = "delete_attachment", tag = "attachments", params(("id" = Uuid, Path)), security(("sessionCookie" = [])),
    responses((status = 204, description = "Đã bỏ tệp chưa đăng"), (status = 401, body = crate::error::ApiError), (status = 404, body = crate::error::ApiError)))]
pub async fn delete(
    State(s): State<AppState>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<StatusCode, AppError> {
    let p = authenticate(&s, &headers).await?;
    svc::delete(&s.db, p.user_id, id).await?;
    if let Some(store) = &s.uploads.store {
        store.remove(id).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

/// Một lượt dọn: xóa hàng hết hạn rồi xóa tệp. Dừng giữa chừng ⇒ còn tệp mồ côi, `sweep_strays` dọn sau.
pub async fn sweep(worker: &PgPool, store: &Store) -> Result<usize, sqlx::Error> {
    let mut n = 0;
    for id in svc::blocked_on_disk(worker, 1000).await? {
        if store.remove(id).await {
            svc::mark_gone(worker, id).await?;
            n += 1;
        }
    }
    loop {
        let ids = svc::sweep(worker, 200).await?;
        for id in &ids {
            store.remove(*id).await;
        }
        n += ids.len();
        if ids.len() < 200 {
            return Ok(n);
        }
    }
}

/// Tệp có trên đĩa nhưng không có trong bảng. Chờ 7 ngày và xóa tối đa 100 tệp mỗi lượt: nếu ai đó khôi phục nhầm một bản
/// sao lưu cũ của database thì còn thời gian phát hiện trước khi mất tệp.
pub async fn sweep_strays(
    worker: &PgPool,
    store: &Store,
    min_age: Duration,
) -> Result<usize, Box<dyn std::error::Error + Send + Sync>> {
    let ids: Vec<Uuid> = files(&store.dir)
        .await?
        .into_iter()
        .filter(|f| f.2 >= min_age)
        .map(|f| f.0)
        .collect();
    let mut stray = svc::unknown(worker, &ids).await?;
    if !stray.is_empty() {
        tracing::warn!(count = stray.len(), "tệp đính kèm không có trong database");
    }
    stray.truncate(100);
    for id in &stray {
        store.remove(*id).await;
    }
    Ok(stray.len())
}

pub async fn sweeper(worker: PgPool, uploads: Uploads) {
    let Some(store) = uploads.store else { return };
    let mut tick = tokio::time::interval(Duration::from_secs(3600));
    for hour in 0u64.. {
        tick.tick().await;
        match sweep(&worker, &store).await {
            Ok(0) => {}
            Ok(n) => tracing::info!(n, "đã dọn tệp đính kèm"),
            Err(e) => tracing::error!(error = %e, "dọn tệp đính kèm bị lỗi"),
        }
        if hour % 24 == 0
            && let Err(e) = sweep_strays(&worker, &store, Duration::from_secs(7 * 86_400)).await
        {
            tracing::error!(error = %e, "kiểm tệp mồ côi bị lỗi");
        }
    }
}
