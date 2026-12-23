//! WebSocket (Phase 4 T2). Giao thức: docs/REALTIME_PROTOCOL.md. Lõi hub ở crate `realtime`; quyền và nội dung ở `services::chat_events`.
use std::{
    collections::{HashMap, HashSet},
    net::SocketAddr,
    sync::Arc,
    time::Duration,
};

use axum::{
    Extension, Json,
    extract::{
        ConnectInfo, State,
        ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use futures_util::StreamExt;
use realtime::{ConnId, Delivery, Handle, Hub, Kill, Out, Resume};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use services::{
    chat,
    chat_events::{self, ChatEvent, Viewer},
    qa::ServiceError,
};
use sqlx::postgres::{PgListener, PgPoolOptions};
use tokio::time::{Instant, timeout};
use uuid::Uuid;

use crate::{
    AppState,
    error::{ApiError, AppError},
    ratelimit::{self, Running},
    session,
};

pub type ChatHub = Hub<ChatEvent>;

/// Tin 8000 ký tự (UTF-8 tối đa 4 byte) + phần bọc JSON. Khung lớn hơn bị từ chối trước khi vào bộ nhớ.
const MAX_FRAME: usize = 64 * 1024;
/// Khung vào: đột biến 40, hồi 10/giây. (Tin nhắn còn chịu giới hạn chat + ghi dùng chung với REST.)
const FRAME_BURST: f64 = 40.0;
const FRAME_RATE: f64 = 10.0;

pub mod close {
    pub const BAD_REQUEST: u16 = 4400;
    /// Vé sai/hết hạn, hoặc phiên đã kết thúc: đăng nhập lại / xin vé mới.
    pub const UNAUTHENTICATED: u16 = 4401;
    pub const HELLO_TIMEOUT: u16 = 4408;
    /// Bị kết nối mới hơn của cùng người dùng thay chỗ: KHÔNG tự nối lại.
    pub const REPLACED: u16 = 4409;
    /// Nhận quá chậm: nối lại với `last_event_id`.
    pub const TOO_SLOW: u16 = 4413;
    pub const RATE_LIMITED: u16 = 4429;
    /// Máy chủ khởi động lại: nối lại sau vài giây (có jitter).
    pub const RESTART: u16 = 1012;
}

#[derive(Serialize, utoipa::ToSchema)]
pub struct WsTicket {
    /// Dùng một lần, gửi trong khung `hello` đầu tiên (không đặt vào URL).
    ticket: String,
    expires_in_secs: u64,
}

#[utoipa::path(post, path = "/api/ws/ticket", operation_id = "create_ws_ticket", tag = "chat",
    responses((status = 201, body = WsTicket), (status = 401, body = ApiError), (status = 403, body = ApiError), (status = 429, body = ApiError)),
    security(("sessionCookie" = [])))]
pub async fn ticket(
    State(s): State<AppState>,
    headers: HeaderMap,
) -> Result<(StatusCode, Json<WsTicket>), AppError> {
    let p = session::authenticate(&s, &headers).await?;
    let hash = session::cookie_hash(&headers).ok_or(AppError::Unauthenticated)?;
    let ttl = s.hub.config().ticket_ttl.as_secs();
    let ticket = s
        .hub
        .issue_ticket(p.user_id, hash)
        .ok_or(AppError::RateLimited {
            retry_after_secs: ttl as u32,
        })?;
    Ok((
        StatusCode::CREATED,
        Json(WsTicket {
            ticket,
            expires_in_secs: ttl,
        }),
    ))
}

/// GET /ws. Origin phải khớp CHÍNH XÁC (trình duyệt không áp CORS cho WebSocket); danh tính đến từ vé trong `hello`.
pub async fn upgrade(
    State(s): State<AppState>,
    peer: Option<Extension<ConnectInfo<SocketAddr>>>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let origin = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok());
    if origin != Some(s.allowed_origin.as_str()) {
        return AppError::BadOrigin.into_response();
    }
    let ip = ratelimit::client_ip(&s, &headers, peer.map(|p| p.0.0));
    let (Some(pending), Some(slot)) = (s.ws_pending.enter(ip), s.hub.slot()) else {
        let mut r = AppError::Unavailable.into_response();
        r.headers_mut()
            .insert(header::RETRY_AFTER, HeaderValue::from_static("10"));
        return r;
    };
    // axum chạy kết nối đã nâng cấp trong một task không ai theo dõi ⇒ giữ token của tracker từ TRƯỚC khi nâng cấp.
    let tracked = s.hub.tracker().token();
    ws.max_message_size(MAX_FRAME)
        .max_frame_size(MAX_FRAME)
        .read_buffer_size(8 * 1024)
        .write_buffer_size(8 * 1024)
        .max_write_buffer_size(2 * 1024 * 1024)
        .on_upgrade(move |mut sock| async move {
            let (code, why) = run(&s, &mut sock, pending).await;
            let frame = Message::Close(Some(CloseFrame {
                code,
                reason: why.into(),
            }));
            // Client chậm/đã đi: không chờ lâu.
            let _ = timeout(Duration::from_secs(1), sock.send(frame)).await;
            drop((sock, slot, tracked));
        })
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
enum In {
    Hello {
        ticket: String,
        last_event_id: Option<String>,
        #[serde(default)]
        channel_ids: Vec<Uuid>,
    },
    Subscribe {
        channel_ids: Vec<Uuid>,
    },
    Unsubscribe {
        channel_ids: Vec<Uuid>,
    },
    Send {
        topic_id: Uuid,
        body_md: String,
        idempotency_key: String,
    },
    Ping,
}

type Closed = (u16, &'static str);
const GONE: Closed = (1000, "bye");

/// Gửi có hạn giờ; ngắt ngay nếu hub đã cắt kết nối trong lúc chờ.
async fn push(
    sock: &mut WebSocket,
    killed: &tokio_util::sync::CancellationToken,
    limit: Duration,
    text: impl Into<axum::extract::ws::Utf8Bytes>,
) -> Result<(), Closed> {
    tokio::select! {
        r = timeout(limit, sock.send(Message::Text(text.into()))) => match r {
            Ok(Ok(())) => Ok(()),
            Ok(Err(_)) => Err(GONE),
            Err(_) => Err((close::TOO_SLOW, "too_slow")),
        },
        () = killed.cancelled() => Err((close::RESTART, "restart")), // lý do thật do `kill_reason` quyết định
    }
}

fn kill_reason(h: &Handle<ChatEvent>) -> Closed {
    match h.reason() {
        Some(Kill::TooSlow) => (close::TOO_SLOW, "too_slow"),
        Some(Kill::Replaced) => (close::REPLACED, "replaced"),
        Some(Kill::SessionEnded) => (close::UNAUTHENTICATED, "session_ended"),
        None => (close::RESTART, "restart"),
    }
}

async fn run(s: &AppState, sock: &mut WebSocket, pending: Running<String>) -> Closed {
    let stop = s.hub.shutdown_token();
    let hello = tokio::select! {
        r = timeout(s.hub.config().hello_timeout, sock.recv()) => r,
        () = stop.cancelled() => return (close::RESTART, "restart"),
    };
    let text = match hello {
        Err(_) => return (close::HELLO_TIMEOUT, "hello_timeout"),
        Ok(Some(Ok(Message::Text(t)))) => t,
        Ok(None | Some(Err(_))) => return GONE,
        Ok(_) => return (close::BAD_REQUEST, "hello_expected"),
    };
    let Ok(In::Hello {
        ticket,
        last_event_id,
        channel_ids,
    }) = serde_json::from_str(&text)
    else {
        return (close::BAD_REQUEST, "hello_expected");
    };
    let Some((user, hash)) = s.hub.redeem_ticket(&ticket) else {
        return (close::UNAUTHENTICATED, "bad_ticket");
    };
    drop(pending); // từ đây đã biết là ai: chịu trần kết nối theo người dùng
    match session::is_valid(s, &hash).await {
        Ok(true) => {}
        Ok(false) => return (close::UNAUTHENTICATED, "session_ended"),
        Err(_) => return (1013, "unavailable"),
    }
    if channel_ids.len() > s.hub.config().channels_per_conn {
        return (close::BAD_REQUEST, "too_many_channels");
    }
    let Ok((granted, denied)) = authorize(s, &hash, &channel_ids).await else {
        return (1013, "unavailable");
    };
    let (mut h, resume, at) = s
        .hub
        .connect(user, hash.clone(), &granted, last_event_id.as_deref());
    match session_loop(s, sock, &mut h, user, &hash, (granted, denied, resume, at)).await {
        // Hub cắt (kể cả khi phát hiện qua lỗi gửi): báo đúng lý do.
        Err(_) if h.killed.is_cancelled() => kill_reason(&h),
        Err(c) => c,
        Ok(never) => match never {},
    }
}

/// Kênh nào phiên này đọc được. Không phân biệt "không tồn tại" và "không có quyền".
async fn authorize(
    s: &AppState,
    hash: &[u8],
    channels: &[Uuid],
) -> Result<(Vec<Uuid>, Vec<Uuid>), ServiceError> {
    let open =
        chat_events::readable_channels(&s.db, hash, channels, session::IDLE_TTL_MINUTES).await?;
    let (ok, no) = channels.iter().partition(|c| open.contains(c));
    Ok((ok, no))
}

type Opening = (Vec<Uuid>, Vec<Uuid>, Resume<ChatEvent>, String);

async fn session_loop(
    s: &AppState,
    sock: &mut WebSocket,
    h: &mut Handle<ChatEvent>,
    user: Uuid,
    hash: &[u8],
    (granted, denied, resume, at): Opening,
) -> Result<std::convert::Infallible, Closed> {
    let cfg = *s.hub.config();
    let killed = h.killed.clone();
    macro_rules! say {
        ($v:expr) => {
            push(sock, &killed, cfg.send_timeout, $v.to_string()).await?
        };
    }
    // Sự kiện mới dồn trong hàng đợi trong lúc phát lại ⇒ thứ tự đúng.
    let mut mode = match resume {
        Resume::Fresh => "fresh",
        Resume::Resync => "resync",
        Resume::Replay(evs) => {
            match replay(s, hash, &evs).await {
                Ok(texts) => {
                    for t in texts {
                        say!(t);
                    }
                    "replayed"
                }
                // Không đọc được nội dung ⇒ không được giả vờ là đã phát lại đủ.
                Err(_) => "resync",
            }
        }
    };
    if mode == "resync" {
        say!(json!({ "type": "resync_required", "event_id": at }));
        mode = "resync_required";
    }
    say!(
        json!({ "type": "ready", "event_id": at, "resume": mode, "channel_ids": granted, "denied_channel_ids": denied })
    );

    let mut ping = tokio::time::interval_at(Instant::now() + cfg.ping_every, cfg.ping_every);
    let mut heard = Instant::now();
    let (mut tokens, mut refilled) = (FRAME_BURST, Instant::now());
    loop {
        tokio::select! {
            () = killed.cancelled() => return Err(GONE),
            out = h.rx.recv() => match out {
                None => return Err(GONE),
                Some(Out::Text(t)) => push(sock, &killed, cfg.send_timeout, t.as_ref()).await?,
                Some(Out::Pong(id)) => say!(json!({ "type": "pong", "event_id": id })),
                Some(Out::Resync(id)) => say!(json!({ "type": "resync_required", "event_id": id })),
                Some(Out::Revoked(c)) => say!(json!({ "type": "unsubscribed", "channel_ids": [c], "reason": "access_lost" })),
            },
            _ = ping.tick() => {
                if heard.elapsed() > cfg.dead_after {
                    return Err((1001, "dead_peer"));
                }
                match timeout(cfg.send_timeout, sock.send(Message::Ping(Default::default()))).await {
                    Ok(Ok(())) => {}
                    Ok(Err(_)) => return Err(GONE),
                    Err(_) => return Err((close::TOO_SLOW, "too_slow")),
                }
            }
            m = sock.recv() => {
                let Some(Ok(m)) = m else { return Err(GONE) };
                heard = Instant::now();
                tokens = (tokens + refilled.elapsed().as_secs_f64() * FRAME_RATE).min(FRAME_BURST) - 1.0;
                refilled = Instant::now();
                if tokens < 0.0 {
                    return Err((close::RATE_LIMITED, "rate_limited"));
                }
                let text = match m {
                    Message::Text(t) => t,
                    Message::Ping(_) | Message::Pong(_) => continue,
                    Message::Close(_) => return Err(GONE),
                    Message::Binary(_) => return Err((close::BAD_REQUEST, "binary_not_supported")),
                };
                let msg = serde_json::from_str::<In>(&text);
                if let Ok(In::Subscribe { channel_ids }) = &msg {
                    // Đăng ký tốn công theo số kênh: 200 kênh tính như 10 khung thường.
                    tokens -= (channel_ids.len() / 20) as f64;
                    if tokens < 0.0 {
                        return Err((close::RATE_LIMITED, "rate_limited"));
                    }
                }
                if let Some(v) = handle(s, h.id, user, hash, msg).await {
                    say!(v);
                }
            }
        }
    }
}

fn error(e: &AppError, reference: Option<&str>) -> Value {
    let (_, code, message) = e.parts();
    json!({ "type": "error", "code": code, "message": message, "ref": reference })
}

/// Xử lý tuần tự từng khung ⇒ một kết nối không thể dồn nhiều truy vấn song song.
async fn handle(
    s: &AppState,
    conn: ConnId,
    user: Uuid,
    hash: &[u8],
    msg: Result<In, serde_json::Error>,
) -> Option<Value> {
    let max = s.hub.config().channels_per_conn;
    match msg {
        Err(_) | Ok(In::Hello { .. }) => {
            Some(error(&AppError::BadRequest("Khung không hợp lệ"), None))
        }
        Ok(In::Ping) => {
            s.hub.pong(conn);
            None
        }
        Ok(In::Unsubscribe { channel_ids }) => {
            s.hub.unsubscribe(conn, &channel_ids);
            Some(
                json!({ "type": "unsubscribed", "channel_ids": channel_ids, "reason": "requested" }),
            )
        }
        Ok(In::Subscribe { channel_ids }) => {
            let too_many = AppError::BadRequest("Quá nhiều kênh trên một kết nối");
            if channel_ids.len() > max {
                return Some(error(&too_many, None));
            }
            match authorize(s, hash, &channel_ids).await {
                Err(e) => Some(error(&e.into(), None)),
                Ok((ok, no)) => Some(if s.hub.subscribe(conn, &ok) {
                    json!({ "type": "subscribed", "channel_ids": ok, "denied_channel_ids": no })
                } else {
                    error(&too_many, None)
                }),
            }
        }
        Ok(In::Send {
            topic_id,
            body_md,
            idempotency_key,
        }) => Some(
            match send(s, user, hash, topic_id, &body_md, &idempotency_key).await {
                Ok(c) => {
                    json!({ "type": "ack", "ref": idempotency_key, "replayed": c.replayed, "message": c.view })
                }
                Err(e) => error(&e, Some(&idempotency_key)),
            },
        ),
    }
}

/// Cùng đường với POST /api/chat-topics/{id}/messages: phiên, hai giới hạn tần suất, idempotency, policy, RLS.
async fn send(
    s: &AppState,
    user: Uuid,
    hash: &[u8],
    topic: Uuid,
    body: &str,
    key: &str,
) -> Result<services::qa::Created, AppError> {
    session::authenticate_hash(s, hash).await?;
    ratelimit::check(s, &format!("write:user:{user}"), s.limits.write).await?;
    ratelimit::check(s, &format!("chat:user:{user}"), s.limits.chat).await?;
    if !(8..=128).contains(&key.len()) {
        return Err(AppError::BadRequest("idempotency_key phải dài 8–128 ký tự"));
    }
    Ok(chat::send_message(&s.db, user, topic, body, Some(key)).await?)
}

/// Phát lại: kiểm quyền lại và đọc nội dung HIỆN TẠI của từng sự kiện cho đúng người này.
async fn replay(
    s: &AppState,
    hash: &[u8],
    evs: &[(String, ChatEvent)],
) -> Result<Vec<String>, ServiceError> {
    let me = [hash.to_vec()];
    let mut who: HashMap<Uuid, Option<Viewer>> = HashMap::new();
    for (_, e) in evs {
        let ch = e.p.channel_id;
        if let std::collections::hash_map::Entry::Vacant(v) = who.entry(ch) {
            let a = chat_events::audience(&s.db, ch, &me, session::IDLE_TTL_MINUTES).await?;
            v.insert(a.into_values().next());
        }
    }
    let Some(user) = who.values().flatten().next().map(|v| v.user) else {
        return Ok(vec![]);
    };
    let mut tx = s.db.begin_as(user).await?;
    let refs: Vec<&ChatEvent> = evs.iter().map(|e| &e.1).collect();
    let loaded = chat_events::load_many(&mut tx, &refs).await?;
    let mut out = vec![];
    for ((id, e), l) in evs.iter().zip(&loaded) {
        if let Some(Some(v)) = who.get(&e.p.channel_id)
            && let Some(l) = l
            && let Some(j) = l.for_viewer(id, v)
        {
            out.push(j.to_string());
        }
    }
    tx.rollback().await?;
    Ok(out)
}

// ---------------------------------------------------------------- dispatcher ----

const PG_CHANNEL: &str = "chat_events";
const HEARTBEAT: Duration = Duration::from_secs(10);
/// Không nghe thấy cả nhịp tim ⇒ kết nối LISTEN đã chết âm thầm.
const SILENCE: Duration = Duration::from_secs(25);
/// Gom các sự kiện ĐÃ đến (không chờ thêm): rỗi ⇒ lô 1, không thêm trễ; bận ⇒ một lần kiểm quyền cho cả kênh.
const BATCH: usize = 128;
/// Số kênh dựng song song = số kết nối DB riêng của dispatcher.
const FANOUT_DB: usize = 4;

/// Nghe NOTIFY và phát. Chạy tới khi tắt máy; mất kết nối ⇒ nối lại rồi `reset` (client tải lại, không âm thầm sót).
pub async fn dispatcher(s: AppState) {
    let stop = s.hub.shutdown_token();
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            e = listen(&s) => tracing::warn!(error = %e, "chat listener dừng, nối lại"),
        }
        tokio::select! {
            () = stop.cancelled() => return,
            () = tokio::time::sleep(Duration::from_secs(1)) => {}
        }
    }
}

async fn listen(s: &AppState) -> sqlx::Error {
    // Pool riêng: LISTEN giữ kết nối mãi; và khi request chiếm hết pool chính, việc phát tin không được bị bỏ đói
    // (đo ở T3: dùng chung pool thì quá tải làm thông lượng phát SỤT chứ không giữ ngang).
    let pool = PgPoolOptions::new()
        .max_connections(1 + FANOUT_DB as u32)
        .acquire_timeout(Duration::from_secs(5))
        .connect_lazy_with((*s.db.pool().connect_options()).clone());
    let mut l = match PgListener::connect_with(&pool).await {
        Ok(l) => l,
        Err(e) => return e,
    };
    if let Err(e) = l.listen(PG_CHANNEL).await {
        return e;
    }
    let db = store::Db::new(pool.clone());
    s.hub.reset(); // SAU khi LISTEN có hiệu lực
    let (tx, mut rx) = tokio::sync::mpsc::channel::<ChatEvent>(1024);
    let lost = |m: &str| sqlx::Error::Protocol(m.to_string());
    let read = async {
        loop {
            match timeout(SILENCE, l.try_recv()).await {
                Err(_) => return lost("mất nhịp tim"),
                Ok(Err(e)) => return e,
                Ok(Ok(None)) => return lost("mất kết nối"),
                Ok(Ok(Some(n))) if n.payload() == "hb" => {}
                Ok(Ok(Some(n))) => match serde_json::from_str(n.payload()) {
                    Ok(ev) => {
                        if tx.send(ev).await.is_err() {
                            return lost("dispatcher đã dừng");
                        }
                    }
                    // Mọi role đều NOTIFY được ⇒ bỏ qua rác thay vì dừng.
                    Err(e) => tracing::error!(error = %e, "payload chat_events không hợp lệ"),
                },
            }
        }
    };
    let beat = async {
        loop {
            tokio::time::sleep(HEARTBEAT).await;
            let r = sqlx::query("SELECT pg_notify($1, 'hb')")
                .bind(PG_CHANNEL)
                .execute(s.db.pool())
                .await;
            if let Err(e) = r {
                tracing::warn!(error = %e, "không gửi được nhịp tim");
            }
        }
    };
    let work = async {
        let mut batch = Vec::with_capacity(BATCH);
        while rx.recv_many(&mut batch, BATCH).await > 0 {
            publish(&s.hub, &db, std::mem::take(&mut batch)).await;
        }
    };
    tokio::select! {
        e = read => e,
        () = beat => lost("beat"),
        () = work => lost("work"),
    }
}

async fn publish(hub: &ChatHub, db: &store::Db, evs: Vec<ChatEvent>) {
    // Cấp id và vào ring theo đúng thứ tự commit; phát xong cũng theo đúng thứ tự đó.
    let pubs: Vec<_> = evs
        .iter()
        .map(|e| hub.begin(e.p.channel_id, e.clone()))
        .collect();
    let mut groups: HashMap<Uuid, Vec<usize>> = HashMap::new();
    for (i, p) in pubs.iter().enumerate() {
        if !p.targets.is_empty() {
            groups.entry(evs[i].p.channel_id).or_default().push(i);
        }
    }
    let mut out: Rendered = pubs.iter().map(|_| vec![]).collect();
    let mut jobs = vec![];
    for (ch, idx) in &groups {
        let items: Vec<_> = idx.iter().map(|i| (&pubs[*i], &evs[*i])).collect();
        jobs.push(render_channel(db, *ch, idx, items));
    }
    let mut work = futures_util::stream::iter(jobs).buffer_unordered(FANOUT_DB);
    while let Some(r) = work.next().await {
        let Some((idx, d)) = r else {
            // Không phát được thì phải nói ra: buộc mọi client tải lại (bỏ cả lô, id cũ đã vô hiệu).
            return hub.reset();
        };
        for (i, d) in idx.iter().zip(d) {
            out[*i] = d;
        }
    }
    drop(work);
    for (p, d) in pubs.into_iter().zip(out) {
        hub.finish(p, d);
    }
}

type Rendered = Vec<Vec<(ConnId, Delivery)>>;

/// None ⇒ đã thử 3 lần vẫn không đọc được DB.
async fn render_channel<'a>(
    db: &store::Db,
    channel: Uuid,
    idx: &'a [usize],
    items: Vec<(&realtime::Publishing, &ChatEvent)>,
) -> Option<(&'a [usize], Rendered)> {
    for attempt in 1..=3u32 {
        match deliveries(db, channel, &items).await {
            Ok(d) => return Some((idx, d)),
            Err(e) => tracing::warn!(attempt, error = %e, "không dựng được sự kiện chat"),
        }
        tokio::time::sleep(Duration::from_millis(200) * attempt).await;
    }
    None
}

/// Dựng nội dung cho các sự kiện của MỘT kênh: một truy vấn quyền + một lần đọc nội dung.
async fn deliveries(
    db: &store::Db,
    channel: Uuid,
    items: &[(&realtime::Publishing, &ChatEvent)],
) -> Result<Rendered, ServiceError> {
    let hashes: HashSet<&Vec<u8>> = items
        .iter()
        .flat_map(|(p, _)| p.targets.iter().map(|t| &t.1))
        .collect();
    let hashes: Vec<Vec<u8>> = hashes.into_iter().cloned().collect();
    let who = chat_events::audience(db, channel, &hashes, session::IDLE_TTL_MINUTES).await?;
    let evs: Vec<&ChatEvent> = items.iter().map(|i| i.1).collect();
    let mut loaded = vec![];
    // Người đọc thay có thể vừa mất quyền giữa hai truy vấn ⇒ thử người khác trước khi kết luận tin không còn.
    for v in who.values().take(3) {
        let mut tx = db.begin_as(v.user).await?;
        loaded = chat_events::load_many(&mut tx, &evs).await?;
        tx.rollback().await?;
        if loaded.iter().all(Option::is_some) {
            break;
        }
    }
    Ok(items
        .iter()
        .enumerate()
        .map(|(i, (p, _))| {
            let l = loaded.get(i).and_then(Option::as_ref);
            let mut cache: HashMap<_, Option<Arc<str>>> = HashMap::new();
            p.targets
                .iter()
                .map(|(conn, hash)| {
                    let d = match (who.get(hash), l) {
                        (None, _) => Delivery::Revoke,
                        (Some(_), None) => Delivery::Skip,
                        (Some(v), Some(l)) => cache
                            .entry(l.class(v))
                            .or_insert_with(|| l.for_viewer(&p.id, v).map(|j| j.to_string().into()))
                            .clone()
                            .map_or(Delivery::Skip, Delivery::Send),
                    };
                    (*conn, d)
                })
                .collect()
        })
        .collect())
}

/// Đóng kết nối của phiên đã hết hạn/bị thu hồi. WebSocket KHÔNG gia hạn phiên: để yên thì vẫn hết hạn idle như REST.
pub async fn session_sweeper(s: AppState) {
    let stop = s.hub.shutdown_token();
    let mut tick = tokio::time::interval(s.hub.config().session_sweep);
    loop {
        tokio::select! {
            () = stop.cancelled() => return,
            _ = tick.tick() => {}
        }
        let all = s.hub.sessions();
        if all.is_empty() {
            continue;
        }
        match session::valid_hashes(&s, &all).await {
            Ok(ok) => {
                let gone: Vec<_> = all.into_iter().filter(|h| !ok.contains(h)).collect();
                s.hub.close_sessions(&gone);
            }
            Err(e) => tracing::warn!(error = %e, "không quét được phiên WebSocket"),
        }
    }
}
