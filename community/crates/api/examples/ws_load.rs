//! Sinh tải WebSocket (Phase 4 T3). Chỉ chạy với DB giả `bench_ws` (bench/ws.sh). Vòng gửi MỞ: nhịp gửi không chờ phản hồi,
//! nên khi máy chủ chậm lại độ trễ đo được tăng thật, không bị che.
//! Token phiên giả: "load-<n>" (seed trong bench/seed_ws.sql).
#![allow(clippy::unwrap_used)]
use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicU64, Ordering::Relaxed},
    },
    time::{Duration, Instant},
};

use futures_util::{SinkExt, StreamExt};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::{Semaphore, mpsc},
};
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

const ADDR: &str = "127.0.0.1:8099";
const ORIGIN: &str = "http://load.test";

#[derive(Default)]
struct Stats {
    events: AtomicU64,
    closed: AtomicU64,
    errors: AtomicU64,
    acks: Mutex<Vec<u32>>,
    lat: Mutex<Vec<u32>>,
    codes: Mutex<HashMap<String, u32>>,
}

async fn ticket(user: usize) -> Option<String> {
    let mut s = TcpStream::connect(ADDR).await.ok()?;
    let r = format!(
        "POST /api/ws/ticket HTTP/1.1\r\nHost: x\r\nOrigin: {ORIGIN}\r\nCookie: __Host-community_session=load-{user}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    );
    s.write_all(r.as_bytes()).await.ok()?;
    let mut b = String::new();
    s.read_to_string(&mut b).await.ok()?;
    Some(b.split("\"ticket\":\"").nth(1)?.split('"').next()?.into())
}

fn pct(v: &mut [u32], p: f64) -> f64 {
    if v.is_empty() {
        return f64::NAN;
    }
    v.sort_unstable();
    f64::from(v[((v.len() - 1) as f64 * p) as usize]) / 1000.0
}

/// (RSS MB, HWM MB, CPU giây) của một tiến trình.
fn proc(pid: &str) -> (f64, f64, f64) {
    let st = std::fs::read_to_string(format!("/proc/{pid}/status")).unwrap_or_default();
    let f = |k: &str| {
        st.lines()
            .find(|l| l.starts_with(k))
            .and_then(|l| l.split_whitespace().nth(1)?.parse::<f64>().ok())
            .unwrap_or(0.0)
            / 1024.0
    };
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default();
    let c: Vec<f64> = s
        .rsplit(')')
        .next()
        .unwrap_or("")
        .split_whitespace()
        .skip(11)
        .take(2)
        .filter_map(|x| x.parse().ok())
        .collect();
    (f("VmRSS:"), f("VmHWM:"), c.iter().sum::<f64>() / 100.0)
}
/// Bộ nhớ kernel dành cho bộ đệm TCP của cả máy (MB).
fn tcp_mem() -> f64 {
    let s = std::fs::read_to_string("/proc/net/sockstat").unwrap_or_default();
    s.lines()
        .find(|l| l.starts_with("TCP:"))
        .and_then(|l| l.rsplit(' ').next()?.parse::<f64>().ok())
        .unwrap_or(0.0)
        * 4.0
        / 1024.0
}
/// CPU cộng dồn của mọi backend PostgreSQL đang sống (kể cả tiến trình đã được postmaster thu hồi).
fn pg_cpu() -> f64 {
    let mut t = 0.0;
    for e in std::fs::read_dir("/proc").unwrap().flatten() {
        let n = e.file_name().to_string_lossy().into_owned();
        if std::fs::read_to_string(format!("/proc/{n}/comm")).is_ok_and(|c| c.trim() == "postgres")
        {
            t += proc(&n).2;
        }
    }
    t
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let arg = |k: &str, d: usize| {
        args.iter()
            .position(|a| a == k)
            .and_then(|i| args[i + 1].parse().ok())
            .unwrap_or(d)
    };
    let (conns, per, rate, secs) = (
        arg("--conns", 100),
        arg("--per-channel", 100),
        arg("--rate", 0),
        arg("--secs", 15),
    );
    let (first, stalled, topics) = (arg("--first", 0), arg("--stalled", 0), arg("--topics", 10));
    let pid = std::env::var("SERVER_PID").unwrap();
    // Người dùng n thuộc community n / per (bench/seed_ws.sql seed theo `per`); id suy ra được từ số thứ tự.
    let chan = |n: usize| format!("00000000-0000-4000-8000-{:012}", n / per);
    let topic = move |n: usize, k: usize| {
        format!(
            "00000000-0000-4001-8000-{:012}",
            (n / per) * 100 + k % topics
        )
    };
    let st = Arc::new(Stats::default());
    let t0 = Instant::now();
    let gate = Arc::new(Semaphore::new(32));
    let before = proc(&pid);
    let mut senders = vec![];
    let ready = Arc::new(AtomicU64::new(0));
    for i in 0..conns {
        let n = first + i;
        let (tx, mut rx) = mpsc::channel::<String>(1000);
        senders.push(tx);
        let (st, gate, ch, ready) = (st.clone(), gate.clone(), chan(n), ready.clone());
        tokio::spawn(async move {
            let permit = gate.acquire().await.unwrap();
            let fail = |s: &Stats| {
                s.errors.fetch_add(1, Relaxed);
            };
            let Some(t) = ticket(n).await else {
                return fail(&st);
            };
            let mut r = format!("ws://{ADDR}/ws").into_client_request().unwrap();
            r.headers_mut().insert("origin", ORIGIN.parse().unwrap());
            // Client đứng im: bộ đệm nhận nhỏ, để dữ liệu tồn nằm ở PHÍA MÁY CHỦ như khi mạng di động nghẽn.
            let sock = tokio::net::TcpSocket::new_v4().unwrap();
            if i < stalled {
                sock.set_recv_buffer_size(32 * 1024).unwrap();
            }
            let Ok(tcp) = sock.connect(ADDR.parse().unwrap()).await else {
                return fail(&st);
            };
            tcp.set_nodelay(true).unwrap(); // như trình duyệt
            let Ok((mut ws, _)) = tokio_tungstenite::client_async(r, tcp).await else {
                return fail(&st);
            };
            let hello = format!(r#"{{"type":"hello","ticket":"{t}","channel_ids":["{ch}"]}}"#);
            ws.send(Message::text(hello)).await.unwrap();
            let mut sent: HashMap<String, Instant> = HashMap::new();
            let mut permit = Some(permit);
            loop {
                tokio::select! {
                    Some(topic) = rx.recv() => {
                        let now = t0.elapsed().as_micros() as u64;
                        let key = format!("k-{n}-{now}");
                        let body = format!("t={now}; Cho em hỏi về yêu cầu của điều khoản 7.2 khi đánh giá nội bộ ạ?");
                        sent.insert(key.clone(), Instant::now());
                        let m = format!(r#"{{"type":"send","topic_id":"{topic}","body_md":"{body}","idempotency_key":"{key}"}}"#);
                        if ws.send(Message::text(m)).await.is_err() { break }
                    }
                    m = ws.next() => {
                        let t = match m {
                            Some(Ok(Message::Text(t))) => t,
                            Some(Ok(Message::Close(f))) => {
                                *st.codes.lock().unwrap().entry(format!("close {:?}", f.map(|f| u16::from(f.code)))).or_default() += 1;
                                break
                            }
                            Some(Ok(_)) => continue,
                            _ => break,
                        };
                        // Tìm chuỗi thay vì parse JSON: máy sinh tải không được thành nút thắt.
                        if let Some(p) = t.find("t=").filter(|_| t.contains(r#""type":"event""#)) {
                            let us: u64 = t[p + 2..].split(';').next().unwrap().parse().unwrap_or(0);
                            st.lat.lock().unwrap().push((t0.elapsed().as_micros() as u64 - us) as u32);
                            st.events.fetch_add(1, Relaxed);
                        } else if t.contains(r#""type":"ack""#) {
                            let k = t.split(r#""ref":""#).nth(1).and_then(|x| x.split('"').next()).unwrap();
                            if let Some(s) = sent.remove(k) { st.acks.lock().unwrap().push(s.elapsed().as_micros() as u32); }
                        } else if t.contains(r#""type":"ready""#) {
                            ready.fetch_add(1, Relaxed);
                            permit = None;
                            if i < stalled { std::future::pending::<()>().await; } // giữ socket, không đọc nữa
                        } else {
                            *st.codes.lock().unwrap().entry(t.chars().take(70).collect()).or_default() += 1;
                        }
                    }
                }
            }
            drop(permit);
            st.closed.fetch_add(1, Relaxed);
        });
    }
    while ready.load(Relaxed) + st.errors.load(Relaxed) + st.closed.load(Relaxed) < conns as u64
        && t0.elapsed() < Duration::from_secs(60)
    {
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let connect_s = t0.elapsed().as_secs_f64();
    tokio::time::sleep(Duration::from_secs(2)).await;
    let (idle, pg0, me0, w) = (proc(&pid), pg_cpu(), proc("self").2, Instant::now());
    let mut offered = 0u64;
    if rate > 0 {
        let mut tick = tokio::time::interval(Duration::from_micros(1_000_000 / rate as u64));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Burst);
        for k in 0..rate * secs {
            tick.tick().await;
            // Xoay vòng qua mọi người gửi không bị "đứng".
            let i = stalled + k % (conns - stalled);
            offered += u64::from(senders[i].try_send(topic(first + i, k)).is_ok());
        }
    } else {
        tokio::time::sleep(Duration::from_secs(secs as u64)).await;
    }
    let el = w.elapsed().as_secs_f64();
    let end = proc(&pid);
    let (pg1, me1) = (pg_cpu(), proc("self").2);
    let (at_end, tcp) = (st.events.load(Relaxed), tcp_mem());
    let mut last = at_end;
    // Chờ cạn (tối đa 20 s) để phân biệt "chậm" với "mất".
    for _ in 0..20 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let n = st.events.load(Relaxed);
        if n == last {
            break;
        }
        last = n;
    }
    let mut lat = std::mem::take(&mut *st.lat.lock().unwrap());
    let mut ack = std::mem::take(&mut *st.acks.lock().unwrap());
    let acks = ack.len() as u64;
    // Mỗi tin tới mọi kết nối còn đọc trong kênh của nó (kênh đầy `per` kết nối).
    let expect = acks * (per.min(conns) - stalled.min(per)) as u64;
    println!(
        "conns={conns} kênh={per} rate={rate}/s secs={secs} | ready={} lỗi={} đóng={} nối={connect_s:.1}s | gửi={offered} ack={acks} khung={last}/{expect} ({:.0}/s) | ack ms p50={:.1} p95={:.1} p99={:.1} | trễ ms p50={:.1} p95={:.1} p99={:.1} max={:.0} | RSS trước={:.0} rỗi={:.0} cuối={:.0} HWM={:.0} MB, TCP kernel={tcp:.0} MB | CPU nhân: api={:.2} pg={:.2} gen={:.2} | {:?}",
        ready.load(Relaxed),
        st.errors.load(Relaxed),
        st.closed.load(Relaxed),
        at_end as f64 / el,
        pct(&mut ack, 0.5),
        pct(&mut ack, 0.95),
        pct(&mut ack, 0.99),
        pct(&mut lat, 0.5),
        pct(&mut lat, 0.95),
        pct(&mut lat, 0.99),
        pct(&mut lat, 1.0),
        before.0,
        idle.0,
        end.0,
        end.1,
        (end.2 - idle.2) / el,
        (pg1 - pg0) / el,
        (me1 - me0) / el,
        st.codes.lock().unwrap()
    );
}
