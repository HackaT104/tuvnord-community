//! Lõi realtime trong tiến trình (ADR-004/020): vé kết nối, đăng ký kênh, ring buffer, hàng đợi gửi có biên, tắt máy.
//! Không biết gì về DB/HTTP: người gọi kiểm quyền và dựng nội dung giữa `begin` và `finish`.
//!
//! Bất biến:
//! * Điểm nối lại là `epoch.seq`. `seq` do hub cấp theo thứ tự nhận ⇒ liên tục, đơn điệu. `epoch` đổi khi khởi động lại
//!   hoặc khi có thể đã sót sự kiện ⇒ điểm cũ không bao giờ bị hiểu nhầm, client phải tải lại (`resync`).
//! * Một sự kiện tới mỗi kết nối đúng một lần: hoặc qua phát lại (đã vào ring lúc `connect`), hoặc qua hàng đợi, không cả hai.
//! * Bộ nhớ có biên: ring, hàng đợi mỗi kết nối, số kết nối, số kênh, số vé đều có trần. Hàng đợi đầy ⇒ ngắt.
use std::{
    collections::{HashMap, HashSet, VecDeque},
    sync::{
        Arc, Mutex, MutexGuard, OnceLock, PoisonError,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use rand::Rng;
use tokio::sync::mpsc;
use tokio_util::{sync::CancellationToken, task::TaskTracker};
use uuid::Uuid;

/// Giá trị khởi điểm, CHƯA hiệu chỉnh bằng phép đo (T3).
#[derive(Clone, Copy, Debug)]
pub struct Config {
    /// Số sự kiện gần nhất giữ để phát lại (toàn hub, chỉ gồm định danh).
    pub ring: usize,
    /// Số sự kiện tối đa phát lại cho một lần nối; hơn nữa thì tải lại qua REST rẻ hơn.
    pub replay_max: usize,
    /// Hàng đợi gửi của mỗi kết nối.
    pub queue: usize,
    /// Tổng kết nối (kể cả chưa `hello`).
    pub max_conns: usize,
    pub conns_per_user: usize,
    pub channels_per_conn: usize,
    pub ticket_ttl: Duration,
    pub tickets_per_user: usize,
    pub hello_timeout: Duration,
    pub ping_every: Duration,
    /// Không nhận được khung nào (kể cả pong) trong khoảng này ⇒ coi như đứt.
    pub dead_after: Duration,
    pub send_timeout: Duration,
    /// Chu kỳ quét phiên hết hạn/bị thu hồi. (Quyền còn được kiểm lại ở MỖI sự kiện.)
    pub session_sweep: Duration,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            ring: 10_000,
            replay_max: 500,
            queue: 256,
            max_conns: 2000,
            conns_per_user: 5,
            channels_per_conn: 200,
            ticket_ttl: Duration::from_secs(30),
            tickets_per_user: 10,
            hello_timeout: Duration::from_secs(5),
            ping_every: Duration::from_secs(25),
            dead_after: Duration::from_secs(60),
            send_timeout: Duration::from_secs(10),
            session_sweep: Duration::from_secs(30),
        }
    }
}

/// Lý do hub chủ động ngắt một kết nối.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kill {
    TooSlow,
    /// Người dùng mở quá số kết nối ⇒ kết nối cũ nhất nhường chỗ (không khóa người dùng sau khi rớt mạng).
    Replaced,
    SessionEnded,
}

pub type ConnId = u64;
pub type SessionHash = Vec<u8>;

/// Thứ nằm trong hàng đợi gửi của một kết nối.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// Chuỗi đã dựng sẵn, dùng chung giữa các kết nối.
    Text(Arc<str>),
    /// Quyền đọc kênh đã mất; hub đã bỏ đăng ký.
    Revoked(Uuid),
    /// Mọi sự kiện có id ≤ id này đã nằm TRƯỚC nó trong hàng đợi.
    Pong(String),
    /// Có thể đã sót sự kiện: tải lại qua REST rồi tiếp tục từ id này (đăng ký kênh vẫn giữ nguyên).
    Resync(String),
}

pub enum Delivery {
    Send(Arc<str>),
    /// Vẫn còn quyền kênh nhưng không được biết sự kiện này.
    Skip,
    Revoke,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Resume<E> {
    /// Không yêu cầu nối lại.
    Fresh,
    Replay(Vec<(String, E)>),
    Resync,
}

struct Conn {
    user: Uuid,
    session: SessionHash,
    tx: mpsc::Sender<Out>,
    kill: CancellationToken,
    reason: Arc<OnceLock<Kill>>,
    /// seq lúc nối: mọi thứ ≤ đây đã được phát lại hoặc nằm trong bản tải REST.
    from: u64,
    /// kênh → seq lúc đăng ký: chỉ nhận qua hàng đợi các sự kiện có seq LỚN HƠN.
    subs: HashMap<Uuid, u64>,
}

struct State<E> {
    epoch: String,
    /// seq đã cấp gần nhất / seq đã phát xong gần nhất.
    head: u64,
    done: u64,
    ring: VecDeque<(u64, Uuid, E)>,
    conns: HashMap<ConnId, Conn>,
    by_channel: HashMap<Uuid, HashSet<ConnId>>,
}

struct Ticket {
    user: Uuid,
    session: SessionHash,
    expires: Instant,
}

struct Inner<E> {
    cfg: Config,
    st: Mutex<State<E>>,
    tickets: Mutex<HashMap<String, Ticket>>,
    slots: Arc<tokio::sync::Semaphore>,
    next: AtomicU64,
    shutdown: CancellationToken,
    tracker: TaskTracker,
}

pub struct Hub<E>(Arc<Inner<E>>);
impl<E> Clone for Hub<E> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

/// Kết nối đã đăng ký. Drop ⇒ tự gỡ khỏi hub.
pub struct Handle<E> {
    hub: Hub<E>,
    pub id: ConnId,
    pub rx: mpsc::Receiver<Out>,
    pub killed: CancellationToken,
    reason: Arc<OnceLock<Kill>>,
}
impl<E> Handle<E> {
    /// None khi bị ngắt do tắt máy.
    pub fn reason(&self) -> Option<Kill> {
        self.reason.get().copied()
    }
}
impl<E> Drop for Handle<E> {
    fn drop(&mut self) {
        self.hub.state().remove(self.id);
    }
}

/// Một sự kiện đang phát: đã có id và đã vào ring, chờ người gọi kiểm quyền và dựng nội dung.
pub struct Publishing {
    seq: u64,
    channel: Uuid,
    pub id: String,
    pub targets: Vec<(ConnId, SessionHash)>,
}

fn random_id(n: usize) -> String {
    rand::rng()
        .sample_iter(rand::distr::Alphanumeric)
        .take(n)
        .map(char::from)
        .collect()
}

impl<E> State<E> {
    fn id(&self, seq: u64) -> String {
        format!("{}.{seq}", self.epoch)
    }
    fn unlink(&mut self, channel: Uuid, conn: ConnId) {
        if let Some(s) = self.by_channel.get_mut(&channel) {
            s.remove(&conn);
            if s.is_empty() {
                self.by_channel.remove(&channel);
            }
        }
    }
    fn remove(&mut self, id: ConnId) {
        if let Some(c) = self.conns.remove(&id) {
            for ch in c.subs.keys() {
                self.unlink(*ch, id);
            }
        }
    }
    fn kill(&mut self, id: ConnId, why: Kill) {
        if let Some(c) = self.conns.get(&id) {
            let _ = c.reason.set(why);
            c.kill.cancel();
        }
        self.remove(id);
    }
    /// Không bao giờ chờ: một client chậm không được làm chậm hub.
    fn push(&mut self, id: ConnId, out: Out) {
        let full = self
            .conns
            .get(&id)
            .is_some_and(|c| c.tx.try_send(out).is_err());
        if full {
            self.kill(id, Kill::TooSlow);
        }
    }
}

impl<E: Clone> Hub<E> {
    pub fn new(cfg: Config) -> Self {
        Self(Arc::new(Inner {
            cfg,
            st: Mutex::new(State {
                epoch: random_id(12),
                head: 0,
                done: 0,
                ring: VecDeque::new(),
                conns: HashMap::new(),
                by_channel: HashMap::new(),
            }),
            tickets: Mutex::new(HashMap::new()),
            slots: Arc::new(tokio::sync::Semaphore::new(cfg.max_conns)),
            next: AtomicU64::new(1),
            shutdown: CancellationToken::new(),
            tracker: TaskTracker::new(),
        }))
    }

    // ---- vé ----

    /// Vé dùng một lần, gắn với phiên. None ⇒ người dùng đang giữ quá nhiều vé chưa dùng.
    pub fn issue_ticket(&self, user: Uuid, session: SessionHash) -> Option<String> {
        let mut t = self
            .0
            .tickets
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let now = Instant::now();
        t.retain(|_, v| v.expires > now);
        if t.values().filter(|v| v.user == user).count() >= self.0.cfg.tickets_per_user {
            return None;
        }
        let token = random_id(43); // ≈ 256 bit
        t.insert(
            token.clone(),
            Ticket {
                user,
                session,
                expires: now + self.0.cfg.ticket_ttl,
            },
        );
        Some(token)
    }

    pub fn redeem_ticket(&self, token: &str) -> Option<(Uuid, SessionHash)> {
        let t = self
            .0
            .tickets
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(token)?;
        (t.expires > Instant::now()).then_some((t.user, t.session))
    }

    // ---- kết nối ----

    /// Một chỗ trong tổng số kết nối; None ⇒ đầy (hoặc đang tắt máy).
    pub fn slot(&self) -> Option<tokio::sync::OwnedSemaphorePermit> {
        if self.0.shutdown.is_cancelled() {
            return None;
        }
        self.0.slots.clone().try_acquire_owned().ok()
    }

    /// Đăng ký kết nối và kênh (người gọi ĐÃ kiểm quyền), đồng thời chụp phần cần phát lại trong cùng khóa.
    /// Trả id hiện tại: client bắt đầu theo dõi từ đây sau khi áp xong phần phát lại.
    pub fn connect(
        &self,
        user: Uuid,
        session: SessionHash,
        channels: &[Uuid],
        last: Option<&str>,
    ) -> (Handle<E>, Resume<E>, String) {
        let cfg = &self.0.cfg;
        let (tx, rx) = mpsc::channel(cfg.queue);
        let id = self.0.next.fetch_add(1, Ordering::Relaxed);
        let killed = self.0.shutdown.child_token();
        let reason = Arc::new(OnceLock::new());
        let mut st = self.state();
        let mut mine: Vec<ConnId> = st
            .conns
            .iter()
            .filter(|(_, c)| c.user == user)
            .map(|(i, _)| *i)
            .collect();
        mine.sort_unstable();
        let extra = (mine.len() + 1).saturating_sub(cfg.conns_per_user);
        for old in mine.into_iter().take(extra) {
            st.kill(old, Kill::Replaced);
        }
        let head = st.head;
        st.conns.insert(
            id,
            Conn {
                user,
                session,
                tx,
                kill: killed.clone(),
                reason: reason.clone(),
                from: head,
                subs: HashMap::new(),
            },
        );
        add_subs(&mut st, id, channels, cfg.channels_per_conn);
        let resume = match last {
            None => Resume::Fresh,
            Some(l) => slice(&st, l, channels, cfg.replay_max),
        };
        let at = st.id(head);
        drop(st);
        let h = Handle {
            hub: self.clone(),
            id,
            rx,
            killed,
            reason,
        };
        (h, resume, at)
    }

    /// Thêm kênh giữa phiên (không phát lại: client đọc REST SAU khi nhận xác nhận). Trả false nếu vượt trần.
    pub fn subscribe(&self, conn: ConnId, channels: &[Uuid]) -> bool {
        let max = self.0.cfg.channels_per_conn;
        add_subs(&mut self.state(), conn, channels, max)
    }

    pub fn unsubscribe(&self, conn: ConnId, channels: &[Uuid]) {
        let mut st = self.state();
        for ch in channels {
            if let Some(c) = st.conns.get_mut(&conn) {
                c.subs.remove(ch);
            }
            st.unlink(*ch, conn);
        }
    }

    /// Xếp `Pong` SAU mọi sự kiện đã phát, để id trong đó an toàn làm điểm nối lại.
    pub fn pong(&self, conn: ConnId) {
        let mut st = self.state();
        let from = st.conns.get(&conn).map_or(0, |c| c.from);
        let id = st.id(st.done.max(from));
        st.push(conn, Out::Pong(id));
    }

    // ---- phát (chỉ MỘT dispatcher gọi, tuần tự) ----

    pub fn begin(&self, channel: Uuid, ev: E) -> Publishing {
        let mut st = self.state();
        st.head += 1;
        let seq = st.head;
        if st.ring.len() >= self.0.cfg.ring {
            st.ring.pop_front();
        }
        st.ring.push_back((seq, channel, ev));
        let targets = st
            .by_channel
            .get(&channel)
            .into_iter()
            .flatten()
            .filter_map(|i| st.conns.get(i).map(|c| (*i, c.session.clone())))
            .collect();
        Publishing {
            seq,
            channel,
            id: st.id(seq),
            targets,
        }
    }

    pub fn finish(&self, p: Publishing, out: Vec<(ConnId, Delivery)>) {
        let mut st = self.state();
        for (id, d) in out {
            // Có thể đã bỏ đăng ký, hoặc bỏ rồi đăng ký lại sau `begin` (khi đó snapshot REST đã gồm sự kiện này).
            let live = st
                .conns
                .get(&id)
                .and_then(|c| c.subs.get(&p.channel))
                .is_some_and(|from| *from < p.seq);
            if !live {
                continue;
            }
            match d {
                Delivery::Send(t) => st.push(id, Out::Text(t)),
                Delivery::Skip => {}
                Delivery::Revoke => {
                    if let Some(c) = st.conns.get_mut(&id) {
                        c.subs.remove(&p.channel);
                    }
                    st.unlink(p.channel, id);
                    st.push(id, Out::Revoked(p.channel));
                }
            }
        }
        st.done = p.seq;
    }

    /// Có thể đã sót sự kiện (mất kết nối LISTEN, không dựng được nội dung) ⇒ epoch mới, mọi client phải tải lại.
    /// Chỉ gọi khi nguồn sự kiện ĐÃ hoạt động trở lại, nếu không bản tải lại có thể vẫn thiếu.
    pub fn reset(&self) {
        let mut st = self.state();
        st.epoch = random_id(12);
        st.ring.clear();
        st.done = st.head;
        let id = st.id(st.head);
        for c in st.conns.keys().copied().collect::<Vec<_>>() {
            st.push(c, Out::Resync(id.clone()));
        }
    }

    // ---- phiên, tắt máy, số liệu ----

    pub fn sessions(&self) -> Vec<SessionHash> {
        let st = self.state();
        let s: HashSet<&SessionHash> = st.conns.values().map(|c| &c.session).collect();
        s.into_iter().cloned().collect()
    }

    pub fn close_sessions(&self, gone: &[SessionHash]) {
        let mut st = self.state();
        let ids: Vec<ConnId> = st
            .conns
            .iter()
            .filter(|(_, c)| gone.contains(&c.session))
            .map(|(i, _)| *i)
            .collect();
        for i in ids {
            st.kill(i, Kill::SessionEnded);
        }
    }

    pub fn connections(&self) -> usize {
        self.state().conns.len()
    }

    pub fn shutdown_token(&self) -> CancellationToken {
        self.0.shutdown.clone()
    }
    pub fn tracker(&self) -> &TaskTracker {
        &self.0.tracker
    }

    /// Báo mọi kết nối đóng rồi chờ chúng xong, tối đa `within`. Trả false nếu hết giờ.
    pub async fn shutdown(&self, within: Duration) -> bool {
        self.0.shutdown.cancel();
        self.0.tracker.close();
        tokio::time::timeout(within, self.0.tracker.wait())
            .await
            .is_ok()
    }
}

impl<E> Hub<E> {
    pub fn config(&self) -> &Config {
        &self.0.cfg
    }
    fn state(&self) -> MutexGuard<'_, State<E>> {
        self.0.st.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn add_subs<E>(st: &mut State<E>, id: ConnId, channels: &[Uuid], max: usize) -> bool {
    let from = st.head;
    let Some(c) = st.conns.get_mut(&id) else {
        return true; // vừa bị ngắt; vòng lặp kết nối sẽ tự thấy
    };
    let new: HashSet<Uuid> = channels
        .iter()
        .filter(|ch| !c.subs.contains_key(ch))
        .copied()
        .collect();
    if c.subs.len() + new.len() > max {
        return false;
    }
    for ch in new {
        c.subs.insert(ch, from);
        st.by_channel.entry(ch).or_default().insert(id);
    }
    true
}

fn slice<E: Clone>(st: &State<E>, last: &str, channels: &[Uuid], max: usize) -> Resume<E> {
    let seq = last
        .split_once('.')
        .filter(|(e, _)| *e == st.epoch)
        .and_then(|(_, s)| s.parse::<u64>().ok());
    let oldest = st.ring.front().map_or(st.head + 1, |r| r.0);
    let Some(seq) = seq.filter(|s| *s <= st.head && s + 1 >= oldest) else {
        return Resume::Resync;
    };
    let mine = st
        .ring
        .iter()
        .skip((seq + 1 - oldest) as usize)
        .filter(|r| channels.contains(&r.1));
    let out: Vec<_> = mine
        .take(max + 1)
        .map(|(s, _, e)| (st.id(*s), e.clone()))
        .collect();
    if out.len() > max {
        return Resume::Resync;
    }
    Resume::Replay(out)
}

#[cfg(test)]
mod tests;
