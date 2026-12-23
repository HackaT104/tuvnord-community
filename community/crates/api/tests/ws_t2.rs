#![allow(clippy::unwrap_used, clippy::expect_used)]
//! T2: WebSocket qua TCP thật, client tokio-tungstenite, PostgreSQL thật (LISTEN/NOTIFY thật).
mod common;
use std::{
    collections::{BTreeMap, BTreeSet},
    net::SocketAddr,
    time::{Duration, Instant},
};

use axum::{
    body::Body,
    http::{Request, StatusCode as S, header},
};
use common::*;
use community_api::{Limits, ws};
use futures_util::{SinkExt, StreamExt};
use realtime::{Config, Delivery};
use serde_json::{Value, json};
use tokio::net::{TcpSocket, TcpStream};
use tokio_tungstenite::{
    WebSocketStream,
    tungstenite::{Error, Message, client::IntoClientRequest},
};
use uuid::Uuid;

fn lim() -> Limits {
    let m = 1_000_000;
    Limits {
        create_content: (m, 60),
        login_ip: (m, 60),
        vote: (m, 60),
        chat: (m, 60),
        search: (m, 60),
        write: (m, 60),
        upload: (1000, 60),
    }
}

struct W {
    e: Env,
    addr: SocketAddr,
    x: Uuid,
    ch: Uuid,
    a: Person,
    b: Person,
    m: Person,
    out: Person,
}
async fn world(rt: Config, l: Limits) -> Option<W> {
    let Some(e) = setup_rt(l, rt).await else {
        eprintln!("SKIPPED t2 tests: env not set");
        return None;
    };
    let (x, y) = (
        community(&e.seeder, "x").await,
        community(&e.seeder, "y").await,
    );
    let a = person(&e, "An", &[(x, "member", "full")]).await;
    let b = person(&e, "Binh", &[(x, "member", "full")]).await;
    let m = person(&e, "Mod", &[(x, "moderator", "full")]).await;
    let out = person(&e, "Out", &[(y, "admin", "full")]).await;
    let ch = sqlx::query_scalar("SELECT id FROM channels WHERE community_id=$1")
        .bind(x)
        .fetch_one(&e.seeder)
        .await
        .unwrap();
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = l.local_addr().unwrap();
    tokio::spawn(axum::serve(l, e.app.clone()).into_future());
    tokio::spawn(ws::dispatcher(e.state.clone()));
    tokio::spawn(ws::session_sweeper(e.state.clone()));
    let w = W {
        e,
        addr,
        x,
        ch,
        a,
        b,
        m,
        out,
    };
    w.listening().await;
    Some(w)
}

type Sock = WebSocketStream<TcpStream>;
struct C {
    s: Sock,
    last: String,
}

impl W {
    async fn listening(&self) {
        for _ in 0..200 {
            let n: i64 = sqlx::query_scalar("SELECT count(*) FROM pg_stat_activity WHERE datname=current_database() AND query ILIKE 'LISTEN%' AND state='idle'")
                .fetch_one(&self.e.seeder).await.unwrap();
            if n == 1 {
                tokio::time::sleep(Duration::from_millis(50)).await;
                return;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
        panic!("không thấy LISTEN");
    }
    async fn call(&self, m: &str, uri: &str, p: &Person, b: Value) -> (S, Value) {
        let req = Request::builder()
            .method(m)
            .uri(uri)
            .header("origin", ORIGIN)
            .header(header::COOKIE, &p.cookie)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(b.to_string()))
            .unwrap();
        let (st, _, t) = send(&self.e.app, req).await;
        (st, serde_json::from_str(&t).unwrap_or(Value::Null))
    }
    async fn ticket(&self, p: &Person) -> String {
        let (st, v) = self.call("POST", "/api/ws/ticket", p, json!({})).await;
        assert_eq!(st, S::CREATED, "{v}");
        v["ticket"].as_str().unwrap().into()
    }
    async fn topic(&self, p: &Person, t: &str) -> Uuid {
        let (st, v) = self
            .call(
                "POST",
                &format!("/api/channels/{}/chat-topics", self.ch),
                p,
                json!({"title": t, "body_md": "mở đầu"}),
            )
            .await;
        assert_eq!(st, S::CREATED, "{v}");
        v["topic_id"].as_str().unwrap().parse().unwrap()
    }
    async fn say(&self, p: &Person, t: Uuid, b: &str) -> Value {
        let (st, v) = self
            .call(
                "POST",
                &format!("/api/chat-topics/{t}/messages"),
                p,
                json!({"body_md": b}),
            )
            .await;
        assert_eq!(st, S::CREATED, "{v}");
        v
    }
    async fn raw(&self, origin: Option<&str>) -> Result<Sock, Error> {
        let mut r = format!("ws://{}/ws", self.addr)
            .into_client_request()
            .unwrap();
        if let Some(o) = origin {
            r.headers_mut().insert("origin", o.parse().unwrap());
        }
        // Bộ đệm nhận nhỏ để test client chậm không phụ thuộc cấu hình kernel.
        let t = TcpSocket::new_v4().unwrap();
        t.set_recv_buffer_size(16 * 1024).unwrap();
        tokio_tungstenite::client_async(r, t.connect(self.addr).await.unwrap())
            .await
            .map(|x| x.0)
    }
    /// Nối + hello + chờ `ready`. Trả kèm các khung nhận trước `ready` (phần phát lại).
    async fn join(&self, p: &Person, last: Option<&str>, chans: &[Uuid]) -> (C, Vec<Value>, Value) {
        let mut c = C {
            s: self.raw(Some(ORIGIN)).await.unwrap(),
            last: String::new(),
        };
        c.tx(json!({"type":"hello","ticket": self.ticket(p).await, "last_event_id": last, "channel_ids": chans})).await;
        let mut pre = vec![];
        loop {
            let v = c.rx().await;
            if v["type"] == "ready" {
                c.last = v["event_id"].as_str().unwrap().into();
                return (c, pre, v);
            }
            pre.push(v);
        }
    }
    async fn on(&self, p: &Person) -> C {
        self.join(p, None, &[self.ch]).await.0
    }
    async fn sql(&self, q: &str) {
        sqlx::raw_sql(q).execute(&self.e.seeder).await.unwrap();
    }
}
impl C {
    async fn tx(&mut self, v: Value) {
        self.s.send(Message::text(v.to_string())).await.unwrap();
    }
    async fn next(&mut self, ms: u64) -> Option<Result<Value, u16>> {
        loop {
            let m = tokio::time::timeout(Duration::from_millis(ms), self.s.next())
                .await
                .ok()?;
            match m {
                Some(Ok(Message::Text(t))) => {
                    let v: Value = serde_json::from_str(&t).unwrap();
                    if v["type"] == "event" {
                        self.last = v["id"].as_str().unwrap().into();
                    }
                    return Some(Ok(v));
                }
                Some(Ok(Message::Close(f))) => return Some(Err(f.map_or(0, |f| f.code.into()))),
                Some(Ok(_)) => {}
                None | Some(Err(_)) => return Some(Err(0)),
            }
        }
    }
    async fn rx(&mut self) -> Value {
        self.next(5000)
            .await
            .expect("hết giờ chờ khung")
            .expect("bị đóng")
    }
    async fn closed(&mut self) -> u16 {
        loop {
            if let Err(c) = self.next(5000).await.expect("chờ đóng") {
                return c;
            }
        }
    }
    /// Mọi khung đã xếp hàng cho tới hiện tại: ping rồi đọc tới pong (pong nằm sau mọi sự kiện đã phát).
    async fn flush(&mut self) -> Vec<Value> {
        tokio::time::sleep(Duration::from_millis(250)).await; // cho NOTIFY + phát xong
        self.tx(json!({"type":"ping"})).await;
        let mut out = vec![];
        loop {
            let v = self.rx().await;
            if v["type"] == "pong" {
                return out;
            }
            out.push(v);
        }
    }
}

#[tokio::test]
async fn handshake_rejects_bad_origin_tickets_and_silence() {
    let rt = Config {
        hello_timeout: Duration::from_millis(300),
        ticket_ttl: Duration::from_millis(700),
        max_conns: 2,
        tickets_per_user: 3,
        ..Default::default()
    };
    let Some(w) = world(rt, lim()).await else {
        return;
    };
    for o in [
        None,
        Some("https://evil.example"),
        Some("https://community.test.evil.example"),
        Some("null"),
        Some("http://community.test"),
    ] {
        match w.raw(o).await {
            Err(Error::Http(r)) => assert_eq!(r.status(), 403, "{o:?}"),
            x => panic!("{o:?} {:?}", x.is_ok()),
        }
    }
    // Vé cần phiên và Origin.
    for (cookie, origin, want) in [
        (None, ORIGIN, 401),
        (Some(&w.a.cookie), "https://evil.example", 403),
    ] {
        let mut r = Request::builder()
            .method("POST")
            .uri("/api/ws/ticket")
            .header("origin", origin);
        if let Some(c) = cookie {
            r = r.header(header::COOKIE, c);
        }
        assert_eq!(
            send(&w.e.app, r.body(Body::empty()).unwrap())
                .await
                .0
                .as_u16(),
            want
        );
    }
    let hello = |t: &str| json!({"type":"hello","ticket":t});
    let open = async |v: Option<Value>| {
        let mut c = C {
            s: w.raw(Some(ORIGIN)).await.unwrap(),
            last: String::new(),
        };
        if let Some(v) = v {
            c.tx(v).await;
        }
        c
    };
    assert_eq!(open(None).await.closed().await, ws::close::HELLO_TIMEOUT);
    assert_eq!(
        open(Some(json!({"type":"ping"}))).await.closed().await,
        ws::close::BAD_REQUEST
    );
    assert_eq!(
        open(Some(hello("bịa"))).await.closed().await,
        ws::close::UNAUTHENTICATED
    );
    // Dùng một lần.
    let t = w.ticket(&w.a).await;
    let mut ok = open(Some(hello(&t))).await;
    assert_eq!(ok.rx().await["type"], "ready");
    assert_eq!(
        open(Some(hello(&t))).await.closed().await,
        ws::close::UNAUTHENTICATED
    );
    // Hết hạn.
    let t = w.ticket(&w.a).await;
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(
        open(Some(hello(&t))).await.closed().await,
        ws::close::UNAUTHENTICATED
    );
    // Phiên bị thu hồi giữa lúc xin vé và lúc dùng.
    let t = w.ticket(&w.b).await;
    w.sql(&format!(
        "UPDATE sessions SET revoked_at=now() WHERE user_id='{}'",
        w.b.id
    ))
    .await;
    assert_eq!(
        open(Some(hello(&t))).await.closed().await,
        ws::close::UNAUTHENTICATED
    );
    // Trần vé/người và trần tổng kết nối.
    for _ in 0..3 {
        w.ticket(&w.m).await;
    }
    assert_eq!(
        w.call("POST", "/api/ws/ticket", &w.m, json!({})).await.0,
        S::TOO_MANY_REQUESTS
    );
    tokio::time::sleep(Duration::from_millis(50)).await;
    let _second = open(None).await;
    match w.raw(Some(ORIGIN)).await {
        Err(Error::Http(r)) => assert_eq!(r.status(), 503),
        _ => panic!("phải hết chỗ"),
    }
}

#[tokio::test]
async fn live_events_are_scoped_and_shaped_per_viewer() {
    let Some(w) = world(Default::default(), lim()).await else {
        return;
    };
    let (mut a, mut b, mut m) = (w.on(&w.a).await, w.on(&w.b).await, w.on(&w.m).await);
    let (mut o, _, ready) = w.join(&w.out, None, &[w.ch]).await;
    assert_eq!(
        (&ready["channel_ids"], &ready["denied_channel_ids"]),
        (&json!([]), &json!([w.ch]))
    );
    o.tx(json!({"type":"subscribe","channel_ids":[w.ch, Uuid::now_v7()]}))
        .await;
    assert_eq!(o.rx().await["channel_ids"], json!([]));

    let t = w.topic(&w.a, "Lịch").await;
    let v = b.rx().await;
    assert_eq!(
        (&v["event"], &v["topic"]["title"], &v["message"]["body_md"]),
        (&json!("chat.message.created"), &json!("Lịch"), &Value::Null)
    );
    assert!(
        a.rx().await["message"]["body_md"].is_string(),
        "tác giả nhận nguồn để sửa"
    );
    m.rx().await;

    // Gửi qua WS: ack + sự kiện; gửi lại cùng khóa ⇒ replayed, không có tin/sự kiện thứ hai. Nội dung giống REST.
    let msg = json!({"type":"send","topic_id":t,"body_md":"**hi** <script>x</script>","idempotency_key":"khoa-0001"});
    for replayed in [false, true] {
        a.tx(msg.clone()).await;
        let ack = loop {
            let v = a.rx().await;
            if v["type"] == "ack" {
                break v;
            }
        };
        assert_eq!(
            (&ack["replayed"], &ack["ref"]),
            (&json!(replayed), &json!("khoa-0001"))
        );
    }
    let got = b.flush().await;
    assert_eq!(got.len(), 1, "{got:?}");
    let rest = w
        .call(
            "GET",
            &format!("/api/chat-topics/{t}/messages"),
            &w.b,
            json!(null),
        )
        .await
        .1;
    assert_eq!(
        got[0]["message"], rest["items"][1],
        "WS và REST phải cho cùng một góc nhìn"
    );
    let uid = got[0]["message"]["uid"].as_str().unwrap().to_string();

    // Sửa, đổi tên topic, xóa.
    w.call(
        "PATCH",
        &format!("/api/chat-messages/{uid}"),
        &w.a,
        json!({"body_md":"đã sửa"}),
    )
    .await;
    w.call(
        "PATCH",
        &format!("/api/chat-topics/{t}"),
        &w.a,
        json!({"title":"Tên mới"}),
    )
    .await;
    w.call(
        "DELETE",
        &format!("/api/chat-messages/{uid}"),
        &w.a,
        json!(null),
    )
    .await;
    let ev = b.flush().await;
    let kinds: Vec<_> = ev.iter().map(|v| v["event"].as_str().unwrap()).collect();
    assert_eq!(
        kinds,
        [
            "chat.message.changed",
            "chat.topic.changed",
            "chat.message.changed"
        ]
    );
    assert_eq!(
        (&ev[1]["topic"]["title"], &ev[1]["message"]),
        (&json!("Tên mới"), &Value::Null)
    );
    assert_eq!(
        (&ev[2]["message"]["status"], &ev[2]["message"]["body_html"]),
        (&json!("deleted"), &json!(""))
    );
    assert!(
        m.flush().await.last().unwrap()["message"]["body_html"]
            .as_str()
            .unwrap()
            .contains("đã sửa"),
        "staff vẫn thấy nội dung đã xóa"
    );

    // Duyệt trước: người khác không nhận gì cho tới khi duyệt; đổi tên topic chưa công khai không lộ tên.
    w.sql("UPDATE communities SET pre_moderation = true").await;
    let nt = w.topic(&w.a, "Bí mật").await;
    w.call(
        "PATCH",
        &format!("/api/chat-topics/{nt}"),
        &w.a,
        json!({"title":"Bí mật 2"}),
    )
    .await;
    assert_eq!(b.flush().await, Vec::<Value>::new());
    assert_eq!(
        a.flush().await.last().unwrap()["topic"]["title"],
        "Bí mật 2"
    );
    let q = w
        .call(
            "GET",
            &format!("/api/communities/{}/review-queue", w.x),
            &w.m,
            json!(null),
        )
        .await
        .1;
    w.call(
        "POST",
        &format!("/api/review-items/{}/resolve", q["items"][0]["id"]),
        &w.m,
        json!({"action":"approve"}),
    )
    .await;
    let ev = b.flush().await;
    assert_eq!(
        (ev.len(), &ev[0]["topic"]["title"]),
        (1, &json!("Bí mật 2"))
    );

    // Bỏ đăng ký.
    b.tx(json!({"type":"unsubscribe","channel_ids":[w.ch]}))
        .await;
    assert_eq!(b.rx().await["type"], "unsubscribed");
    w.say(&w.m, t, "sau khi bỏ").await;
    assert!(b.flush().await.is_empty());
    assert!(
        o.flush().await.is_empty(),
        "người ngoài không nhận bất cứ gì từ đầu tới cuối"
    );
    // Khung rác không làm rớt kết nối.
    b.tx(json!({"type":"lạ"})).await;
    assert_eq!(b.rx().await["code"], "bad_request");
}

/// AC chính: mất mạng (đứt TCP, không close) trong lúc có người gửi ⇒ nối lại không mất, không trùng.
/// `OFFLINE_SECS` (mặc định 1) cho phép chạy đúng kịch bản 30 s; vòng đệm tính theo SỐ sự kiện nên thời gian không đổi kết quả.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn offline_then_resume_loses_nothing_and_duplicates_nothing() {
    let secs: u64 = std::env::var("OFFLINE_SECS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(1);
    let Some(w) = world(Default::default(), lim()).await else {
        return;
    };
    let t = w.topic(&w.a, "T").await;
    let end = Instant::now() + Duration::from_secs(secs + 3);
    let sender = async |p: &Person| {
        let mut n = 0;
        while Instant::now() < end {
            w.say(p, t, "x").await;
            n += 1;
            // ≤ 500 sự kiện trong lúc rớt (replay_max) kể cả khi chạy 30 s.
            tokio::time::sleep(Duration::from_millis(if secs > 5 { 200 } else { 10 })).await;
        }
        n
    };
    let reader = async {
        let (mut c, _, _) = w.join(&w.b, None, &[w.ch]).await;
        let (mut ids, mut msgs, mut resumed) = (vec![], vec![], 0);
        let take = |v: &Value, ids: &mut Vec<String>, msgs: &mut Vec<i64>| {
            if v["type"] == "event" {
                ids.push(v["id"].as_str().unwrap().into());
                msgs.push(v["message"]["id"].as_i64().unwrap());
            }
        };
        // Nhiều lần đứt ngắn, rồi một lần dài.
        for off in [0, 50, 5, 120, secs * 1000] {
            for _ in 0..7 {
                let v = c.rx().await;
                take(&v, &mut ids, &mut msgs);
            }
            let last = c.last.clone();
            drop(c); // đứt: khung đã gửi mà chưa đọc bị mất
            tokio::time::sleep(Duration::from_millis(off)).await;
            let (c2, pre, ready) = w.join(&w.b, Some(&last), &[w.ch]).await;
            assert_eq!(ready["resume"], "replayed");
            for v in &pre {
                take(v, &mut ids, &mut msgs);
            }
            resumed += pre.len();
            c = c2;
        }
        while Instant::now() < end + Duration::from_millis(300) {
            if let Some(Ok(v)) = c.next(100).await {
                take(&v, &mut ids, &mut msgs);
            }
        }
        for v in c.flush().await {
            take(&v, &mut ids, &mut msgs);
        }
        (ids, msgs, resumed)
    };
    let first: i64 = sqlx::query_scalar("SELECT max(id) FROM chat_messages")
        .fetch_one(&w.e.seeder)
        .await
        .unwrap();
    // Người đọc nối TRƯỚC khi có người gửi: chờ một nhịp.
    let late = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        tokio::join!(sender(&w.a), sender(&w.m))
    };
    let ((ids, msgs, resumed), (n1, n2)) = tokio::join!(reader, late);
    let db: Vec<i64> =
        sqlx::query_scalar("SELECT id FROM chat_messages WHERE topic_id=$1 AND id>$2 ORDER BY id")
            .bind(t)
            .bind(first)
            .fetch_all(&w.e.seeder)
            .await
            .unwrap();
    println!(
        "offline {secs}s: {} tin, {resumed} qua phát lại, 5 lần nối lại",
        db.len()
    );
    assert_eq!(db.len(), n1 + n2);
    assert!(resumed > 5);
    assert_eq!(msgs, db, "đủ, đúng thứ tự, không trùng");
    assert_eq!(ids.iter().collect::<BTreeSet<_>>().len(), ids.len());
}

#[tokio::test]
async fn overflow_and_foreign_ids_require_resync() {
    let rt = Config {
        ring: 5,
        ..Default::default()
    };
    let Some(w) = world(rt, lim()).await else {
        return;
    };
    let t = w.topic(&w.a, "T").await;
    let c = w.on(&w.b).await;
    let last = c.last.clone();
    drop(c);
    for _ in 0..5 {
        w.say(&w.a, t, "x").await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (c, pre, r) = w.join(&w.b, Some(&last), &[w.ch]).await;
    assert_eq!(
        (pre.len(), &r["resume"]),
        (5, &json!("replayed")),
        "vừa khít vòng đệm"
    );
    drop(c);
    w.say(&w.a, t, "tràn").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    for l in [last.as_str(), "epochkhac.3", "rác"] {
        let (mut c, pre, r) = w.join(&w.b, Some(l), &[w.ch]).await;
        assert_eq!(
            (&pre[0]["type"], &r["resume"]),
            (&json!("resync_required"), &json!("resync_required")),
            "{l}"
        );
        // Vẫn được đăng ký: tiếp tục nhận tin mới sau khi tải lại.
        w.say(&w.a, t, "mới").await;
        assert_eq!(c.rx().await["type"], "event");
    }
    // Mất quyền trong lúc rớt mạng ⇒ phát lại không đưa nội dung.
    let c = w.on(&w.b).await;
    let last = c.last.clone();
    drop(c);
    w.say(&w.a, t, "riêng tư").await;
    w.sql(&format!(
        "UPDATE memberships SET valid_to=now()-interval '1 second' WHERE user_id='{}'",
        w.b.id
    ))
    .await;
    let (_, pre, r) = w.join(&w.b, Some(&last), &[w.ch]).await;
    assert!(
        pre.is_empty() && r["channel_ids"] == json!([]),
        "{pre:?} {r}"
    );
}

/// outbox.id cấp trước commit: sự kiện commit muộn có id nhỏ hơn vẫn phải tới; transaction rollback thì không.
#[tokio::test]
async fn late_commits_are_delivered_and_rollbacks_are_not() {
    let Some(w) = world(Default::default(), lim()).await else {
        return;
    };
    let t = w.topic(&w.a, "T").await;
    let mut b = w.on(&w.b).await;
    let ins = "INSERT INTO outbox(event_type,payload) SELECT 'chat.message.changed', jsonb_build_object('uid',uid,'topic_id',topic_id,'channel_id',channel_id,'community_id',community_id) FROM chat_messages WHERE topic_id=$1 RETURNING id";
    let (mut t1, mut t2, mut t3) = (
        w.e.worker.begin().await.unwrap(),
        w.e.worker.begin().await.unwrap(),
        w.e.worker.begin().await.unwrap(),
    );
    let id1: i64 = sqlx::query_scalar(ins)
        .bind(t)
        .fetch_one(&mut *t1)
        .await
        .unwrap();
    let _id3: i64 = sqlx::query_scalar(ins)
        .bind(t)
        .fetch_one(&mut *t3)
        .await
        .unwrap();
    let id2: i64 = sqlx::query_scalar(ins)
        .bind(t)
        .fetch_one(&mut *t2)
        .await
        .unwrap();
    assert!(id1 < id2);
    t2.commit().await.unwrap();
    assert_eq!(b.flush().await.len(), 1);
    t3.rollback().await.unwrap();
    t1.commit().await.unwrap();
    assert_eq!(
        b.flush().await.len(),
        1,
        "commit muộn phải tới, rollback thì không"
    );
}

#[tokio::test]
async fn slow_client_is_cut_without_hurting_others() {
    let rt = Config {
        queue: 16,
        send_timeout: Duration::from_secs(30),
        ..Default::default()
    };
    let Some(w) = world(rt, lim()).await else {
        return;
    };
    let t = w.topic(&w.a, "T").await;
    let mut slow = w.on(&w.a).await;
    let mut ok = w.on(&w.b).await;
    // Bơm thẳng khung lớn qua hub (cùng đường hàng đợi/socket) để lấp đầy bộ đệm TCP nhanh.
    let big: std::sync::Arc<str> = json!({"type":"event","id":"0.0","pad":"y".repeat(200_000)})
        .to_string()
        .into();
    let ev = |t| services::chat_events::ChatEvent {
        event: "chat.topic.changed".into(),
        p: services::chat_events::EventIds {
            community_id: w.x,
            channel_id: w.ch,
            topic_id: t,
            uid: None,
        },
    };
    let hub = &w.e.state.hub;
    let (mut n, mut got) = (0, 0);
    while hub.connections() == 2 && n < 2000 {
        let p = hub.begin(w.ch, ev(t));
        let d = p
            .targets
            .iter()
            .map(|x| (x.0, Delivery::Send(big.clone())))
            .collect();
        hub.finish(p, d);
        n += 1;
        got += usize::from(ok.rx().await["type"] == "event");
    }
    println!("client chậm bị cắt sau {n} khung 200 KB");
    assert_eq!(hub.connections(), 1, "client chậm phải bị cắt");
    assert_eq!(got, n);
    w.say(&w.m, t, "sau").await;
    assert_eq!(ok.rx().await["message"]["body_html"], "<p>sau</p>\n");
    // Task của kết nối chậm thực sự kết thúc (không treo ở send 30 s).
    let start = Instant::now();
    while w.e.state.hub.tracker().len() > 1 && start.elapsed() < Duration::from_secs(5) {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(w.e.state.hub.tracker().len(), 1);
    // Client chậm rồi cũng thấy đứt sau khi đọc hết bộ đệm.
    slow.closed().await;
}

#[tokio::test]
async fn access_loss_stops_events_immediately() {
    // Quét phiên cố tình rất thưa: chứng minh việc dừng đến từ kiểm quyền lúc phát.
    let rt = Config {
        session_sweep: Duration::from_secs(3600),
        ..Default::default()
    };
    let Some(w) = world(rt, lim()).await else {
        return;
    };
    let t = w.topic(&w.a, "T").await;
    let mut control = w.on(&w.m).await;
    let id = w.b.id;
    let x = w.x;
    let cases = [
        (
            "membership hết hạn",
            format!("UPDATE memberships SET valid_to=now()-interval '1s' WHERE user_id='{id}'"),
            format!("UPDATE memberships SET valid_to=NULL WHERE user_id='{id}'"),
        ),
        (
            "suspend community",
            format!(
                "INSERT INTO user_sanctions(created_by,user_id,community_id,kind,reason) VALUES ('{id}','{id}','{x}','suspend','x')"
            ),
            format!("DELETE FROM user_sanctions WHERE user_id='{id}'"),
        ),
        (
            "suspend toàn hệ thống",
            format!(
                "INSERT INTO user_sanctions(created_by,user_id,kind,reason) VALUES ('{id}','{id}','suspend','x')"
            ),
            format!("DELETE FROM user_sanctions WHERE user_id='{id}'"),
        ),
        (
            "kênh thành private",
            "UPDATE channels SET is_private=true".into(),
            "UPDATE channels SET is_private=false".into(),
        ),
        (
            "tài khoản LMS bị khóa",
            format!("UPDATE users SET status='lms_disabled' WHERE id='{id}'"),
            format!("UPDATE users SET status='active' WHERE id='{id}'"),
        ),
        (
            "phiên bị thu hồi trong DB",
            format!("UPDATE sessions SET revoked_at=now() WHERE user_id='{id}'"),
            format!("UPDATE sessions SET revoked_at=NULL WHERE user_id='{id}'"),
        ),
        (
            "phiên idle quá 60 phút",
            format!(
                "UPDATE sessions SET last_seen_at=now()-interval '61 min' WHERE user_id='{id}'"
            ),
            format!("UPDATE sessions SET last_seen_at=now() WHERE user_id='{id}'"),
        ),
    ];
    for (why, off, on) in cases {
        let mut b = w.on(&w.b).await;
        w.say(&w.m, t, "trước").await;
        assert_eq!(b.rx().await["type"], "event", "{why}: đối chứng dương");
        w.sql(&off).await;
        w.say(&w.m, t, "sau khi mất quyền").await;
        let v = b.rx().await;
        assert_eq!(
            (&v["type"], &v["reason"]),
            (&json!("unsubscribed"), &json!("access_lost")),
            "{why}: {v}"
        );
        w.sql(&on).await;
        // Có lại quyền cũng không tự nhận lại: phải đăng ký lại.
        w.say(&w.m, t, "sau khi có lại").await;
        assert!(b.flush().await.is_empty(), "{why}");
        b.tx(json!({"type":"subscribe","channel_ids":[w.ch]})).await;
        assert_eq!(b.rx().await["channel_ids"], json!([w.ch]), "{why}");
    }
    assert_eq!(control.flush().await.len(), 21, "người còn quyền nhận đủ");
    // Silence chỉ cấm gửi, không cấm đọc.
    let mut b = w.on(&w.b).await;
    w.sql(&format!("INSERT INTO user_sanctions(created_by,user_id,community_id,kind,reason) VALUES ('{id}','{id}','{x}','silence','x')")).await;
    w.say(&w.m, t, "y").await;
    assert_eq!(b.rx().await["type"], "event");
    b.tx(json!({"type":"send","topic_id":t,"body_md":"x","idempotency_key":"khoa-0002"}))
        .await;
    assert_eq!(b.rx().await["code"], "forbidden");
    // Đăng xuất ⇒ đóng ngay.
    let r = Request::builder()
        .method("POST")
        .uri("/api/logout")
        .header("origin", ORIGIN)
        .header(header::COOKIE, &w.b.cookie)
        .body(Body::empty())
        .unwrap();
    send(&w.e.app, r).await;
    assert_eq!(b.closed().await, ws::close::UNAUTHENTICATED);
}

#[tokio::test]
async fn sweeper_closes_dead_sessions_and_ws_does_not_extend_them() {
    let rt = Config {
        session_sweep: Duration::from_millis(100),
        ..Default::default()
    };
    let Some(w) = world(rt, lim()).await else {
        return;
    };
    let mut b = w.on(&w.b).await;
    // Lùi mốc: phiên vừa dùng trong vòng 1 phút thì cả REST cũng không ghi lại, test sẽ không chứng minh được gì.
    w.sql("UPDATE sessions SET last_seen_at = now() - interval '10 min'")
        .await;
    let seen = "SELECT last_seen_at::text FROM sessions WHERE user_id=$1";
    let before: String = sqlx::query_scalar(seen)
        .bind(w.b.id)
        .fetch_one(&w.e.seeder)
        .await
        .unwrap();
    b.flush().await;
    let after: String = sqlx::query_scalar(seen)
        .bind(w.b.id)
        .fetch_one(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(before, after, "mở tab/ping không được gia hạn phiên");
    w.sql(&format!(
        "UPDATE sessions SET expires_at=now() WHERE user_id='{}'",
        w.b.id
    ))
    .await;
    assert_eq!(b.closed().await, ws::close::UNAUTHENTICATED);
}

/// chat_audience (SQL) phải cho cùng kết quả với REST trên toàn bộ tổ hợp vai trò × truy cập × hạn × xử phạt × kênh private.
#[tokio::test]
async fn audience_agrees_with_rest_policy() {
    let Some(w) = world(Default::default(), lim()).await else {
        return;
    };
    let mut people = vec![];
    for role in ["member", "expert", "moderator", "admin"] {
        for access in ["full", "readonly"] {
            for state in [
                "ok",
                "expired",
                "suspend",
                "silence",
                "expired_suspend",
                "channel_member",
                "none",
                "disabled",
            ] {
                let p = person(&w.e, "P", &[(w.x, role, access)]).await;
                let id = p.id;
                let x = w.x;
                let ch = w.ch;
                match state {
                    "expired" => w.sql(&format!("UPDATE memberships SET valid_to=now() WHERE user_id='{id}'")).await,
                    "none" => w.sql(&format!("DELETE FROM memberships WHERE user_id='{id}'")).await,
                    "suspend" | "silence" => w.sql(&format!("INSERT INTO user_sanctions(created_by,user_id,community_id,kind,reason) VALUES ('{id}','{id}','{x}','{state}','x')")).await,
                    "expired_suspend" => w.sql(&format!("INSERT INTO user_sanctions(created_by,user_id,community_id,kind,reason,created_at,expires_at) VALUES ('{id}','{id}','{x}','suspend','x',now()-interval '2h',now()-interval '1h')")).await,
                    "channel_member" => w.sql(&format!("INSERT INTO channel_members(channel_id,user_id) VALUES ('{ch}','{id}')")).await,
                    "disabled" => w.sql(&format!("UPDATE users SET status='lms_disabled' WHERE id='{id}'")).await,
                    _ => {}
                }
                people.push((format!("{role}/{access}/{state}"), p));
            }
        }
    }
    for g in ["super_admin", "lms_admin"] {
        for member in [true, false] {
            let memb = [(w.x, "member", "full")];
            let p = person(&w.e, "G", &memb[..usize::from(member)]).await;
            w.sql(&format!(
                "UPDATE users SET role_cache='{g}' WHERE id='{}'",
                p.id
            ))
            .await;
            people.push((format!("{g}/{member}"), p));
        }
    }
    let mut tally = BTreeMap::new();
    for private in [false, true] {
        w.sql(&format!("UPDATE channels SET is_private={private}"))
            .await;
        for (name, p) in &people {
            let rest =
                w.call(
                    "GET",
                    &format!("/api/channels/{}/chat-topics", w.ch),
                    p,
                    json!(null),
                )
                .await
                .0 == S::OK;
            let hash = community_api::session::hash_token(p.cookie.split_once('=').unwrap().1);
            let live = !services::chat_events::audience(&w.e.db, w.ch, &[hash], 60)
                .await
                .unwrap()
                .is_empty();
            assert_eq!(live, rest, "{name} private={private}");
            *tally.entry((private, live)).or_insert(0) += 1;
        }
    }
    println!("{tally:?}");
    assert!(
        tally.len() == 4 && tally.values().all(|n| *n > 5),
        "cả hai chiều phải có mẫu: {tally:?}"
    );
}

#[tokio::test]
async fn frame_flood_chat_limit_and_connection_cap() {
    let rt = Config {
        conns_per_user: 2,
        ..Default::default()
    };
    let Some(w) = world(
        rt,
        Limits {
            chat: (3, 60),
            ..lim()
        },
    )
    .await
    else {
        return;
    };
    let t = w.topic(&w.a, "T").await; // 1
    let mut a = w.on(&w.a).await;
    let mut codes = vec![];
    for i in 0..3 {
        a.tx(json!({"type":"send","topic_id":t,"body_md":"x","idempotency_key":format!("khoa-000{i}")})).await;
        codes.push(loop {
            let v = a.rx().await;
            if v["type"] != "event" {
                break v["code"].as_str().unwrap_or("ack").to_string();
            }
        });
    }
    assert_eq!(
        codes,
        ["ack", "ack", "rate_limited"],
        "dùng chung hạn mức với REST"
    );
    // Kết nối thứ 3 đẩy cái cũ nhất ra.
    let _a2 = w.on(&w.a).await;
    let mut a3 = w.on(&w.a).await;
    assert_eq!(a.closed().await, ws::close::REPLACED);
    for _ in 0..60 {
        if a3
            .s
            .send(Message::text(r#"{"type":"ping"}"#))
            .await
            .is_err()
        {
            break;
        }
    }
    assert_eq!(a3.closed().await, ws::close::RATE_LIMITED);
    // Khung quá lớn.
    let mut b = w.on(&w.b).await;
    let _ = b.s.send(Message::text("x".repeat(100_000))).await;
    b.closed().await;
}

#[tokio::test]
async fn losing_the_listen_connection_forces_resync_then_recovers() {
    let Some(w) = world(Default::default(), lim()).await else {
        return;
    };
    let t = w.topic(&w.a, "T").await;
    let mut b = w.on(&w.b).await;
    let old = b.last.clone();
    w.sql("SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE datname=current_database() AND query ILIKE 'LISTEN%' AND pid<>pg_backend_pid()").await;
    let missed = w.say(&w.a, t, "trong lúc mất LISTEN").await;
    let v = b.rx().await;
    assert_eq!(v["type"], "resync_required", "{v}");
    assert_ne!(v["event_id"], old.as_str());
    // Báo resync SAU khi LISTEN lại ⇒ tải REST lúc này chắc chắn có tin bị sót.
    let rest = w
        .call(
            "GET",
            &format!("/api/chat-topics/{t}/messages"),
            &w.b,
            json!(null),
        )
        .await
        .1;
    assert!(rest.to_string().contains(missed["uid"].as_str().unwrap()));
    w.say(&w.a, t, "sau").await;
    assert_eq!(b.rx().await["type"], "event");
    assert_eq!(
        w.join(&w.b, Some(&old), &[w.ch]).await.2["resume"],
        "resync_required"
    );
}

#[tokio::test]
async fn hub_shutdown_closes_everyone_quickly() {
    let Some(w) = world(Default::default(), lim()).await else {
        return;
    };
    let mut cs = vec![w.on(&w.a).await, w.on(&w.b).await, w.on(&w.m).await];
    let idle = w.raw(Some(ORIGIN)).await.unwrap(); // chưa hello
    let t = Instant::now();
    assert!(w.e.state.hub.shutdown(Duration::from_secs(5)).await);
    assert!(t.elapsed() < Duration::from_secs(2), "{:?}", t.elapsed());
    for c in &mut cs {
        assert_eq!(c.closed().await, ws::close::RESTART);
    }
    drop(idle);
    assert!(matches!(w.raw(Some(ORIGIN)).await, Err(Error::Http(r)) if r.status() == 503));
}

/// Binary thật: SIGTERM khi đang có WebSocket ⇒ client nhận 1012 và tiến trình thoát mã 0, không treo.
#[tokio::test]
async fn sigterm_exits_cleanly_with_open_websockets() {
    let Some(w) = world(Default::default(), lim()).await else {
        return;
    };
    let db =
        w.e.db
            .pool()
            .connect_options()
            .get_database()
            .unwrap()
            .to_string();
    let hp = std::env::var("TEST_HOST_PORT").unwrap();
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let bind = format!("127.0.0.1:{port}");
    let mut child = tokio::process::Command::new(env!("CARGO_BIN_EXE_community-api"))
        .env(
            "DATABASE_URL",
            format!("postgres://community_app@{hp}/{db}"),
        )
        .env("LMS_HMAC_KEY", "test-only-key-not-secret-0123456789")
        .env("LMS_API_URL", "http://127.0.0.1:1")
        .env("LMS_AUTHORIZE_URL", "http://127.0.0.1:1/a")
        .env("ALLOWED_ORIGIN", ORIGIN)
        .env("BIND", &bind)
        .env_remove("WORKER_DATABASE_URL")
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let addr: SocketAddr = bind.parse().unwrap();
    let mut tcp = None;
    for _ in 0..100 {
        if let Ok(t) = TcpStream::connect(addr).await {
            tcp = Some(t);
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    // Xin vé qua HTTP thật.
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let mut tcp = tcp.unwrap();
    let r = format!(
        "POST /api/ws/ticket HTTP/1.1\r\nHost: x\r\nOrigin: {ORIGIN}\r\nCookie: {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
        w.a.cookie
    );
    tcp.write_all(r.as_bytes()).await.unwrap();
    let mut s = String::new();
    tcp.read_to_string(&mut s).await.unwrap();
    let ticket: Value =
        serde_json::from_str(&s[s.find('{').unwrap()..=s.rfind('}').unwrap()]).unwrap();
    let mut req = format!("ws://{addr}/ws").into_client_request().unwrap();
    req.headers_mut().insert("origin", ORIGIN.parse().unwrap());
    let sock = tokio_tungstenite::client_async(req, TcpStream::connect(addr).await.unwrap())
        .await
        .unwrap()
        .0;
    let mut c = C {
        s: sock,
        last: String::new(),
    };
    c.tx(json!({"type":"hello","ticket":ticket["ticket"],"channel_ids":[w.ch]}))
        .await;
    while c.rx().await["type"] != "ready" {}
    let t = Instant::now();
    std::process::Command::new("kill")
        .args(["-TERM", &child.id().unwrap().to_string()])
        .status()
        .unwrap();
    assert_eq!(c.closed().await, ws::close::RESTART);
    let st = tokio::time::timeout(Duration::from_secs(10), child.wait())
        .await
        .expect("tiến trình treo")
        .unwrap();
    println!("SIGTERM → thoát sau {:?}", t.elapsed());
    assert!(st.success(), "{st}");
}

/// Kết nối LISTEN chết ÂM THẦM (không có lỗi TCP): đóng băng tiến trình backend của cluster test. Chỉ nhịp tim phát hiện được.
/// Bỏ qua mặc định: mất ~30 s và cần quyền gửi tín hiệu tới tiến trình PostgreSQL cục bộ (không chạy được với PG trong container).
#[tokio::test]
#[ignore = "cần kill -STOP lên backend PostgreSQL cục bộ, ~30 s"]
async fn silent_listen_death_is_detected_by_heartbeat() {
    let Some(w) = world(Default::default(), lim()).await else {
        return;
    };
    let t = w.topic(&w.a, "T").await;
    let mut b = w.on(&w.b).await;
    let pid: i32 = sqlx::query_scalar("SELECT pid FROM pg_stat_activity WHERE datname=current_database() AND query ILIKE 'LISTEN%' AND pid<>pg_backend_pid()")
        .fetch_one(&w.e.seeder).await.unwrap();
    let sig = |s: &str| {
        assert!(
            std::process::Command::new("kill")
                .args([s, &pid.to_string()])
                .status()
                .unwrap()
                .success()
        )
    };
    sig("-STOP");
    let start = Instant::now();
    w.say(&w.a, t, "bị sót").await;
    let r = b.next(40_000).await;
    sig("-CONT");
    println!("phát hiện sau {:?}", start.elapsed());
    assert_eq!(
        r.expect("không phát hiện được").unwrap()["type"],
        "resync_required"
    );
    w.say(&w.a, t, "sau").await;
    assert_eq!(b.rx().await["type"], "event");
}

/// Gom lô (T3): nhiều kênh phát dồn dập ⇒ mỗi người vẫn nhận đủ, đúng kênh, đúng thứ tự chung.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn batched_fanout_keeps_order_across_channels() {
    let Some(w) = world(Default::default(), lim()).await else {
        return;
    };
    let (st, v) = w
        .call(
            "POST",
            &format!("/api/communities/{}/channels", w.x),
            &w.m,
            json!({"slug":"hai","name":"Hai"}),
        )
        .await;
    assert_eq!(st, S::FORBIDDEN, "{v}");
    let ch2 = Uuid::now_v7();
    w.sql(&format!(
        "INSERT INTO channels(id,community_id,slug,name) VALUES ('{ch2}','{}','hai','Hai')",
        w.x
    ))
    .await;
    let t1 = w.topic(&w.a, "T1").await;
    let (_, v) = w
        .call(
            "POST",
            &format!("/api/channels/{ch2}/chat-topics"),
            &w.a,
            json!({"title":"T2","body_md":"x"}),
        )
        .await;
    let t2: Uuid = v["topic_id"].as_str().unwrap().parse().unwrap();
    let (mut both, _, _) = w.join(&w.b, None, &[w.ch, ch2]).await;
    let (mut one, _, _) = w.join(&w.a, None, &[ch2]).await;
    // Một transaction = 300 sự kiện NOTIFY đến cùng lúc ⇒ chắc chắn có lô lớn, xen kẽ hai kênh.
    let sql = "INSERT INTO outbox(event_type,payload) SELECT 'chat.topic.changed', jsonb_build_object('topic_id',t.id,'channel_id',t.channel_id,'community_id',t.community_id)
        FROM generate_series(1,150) g, chat_topics t WHERE t.id IN ($1,$2) ORDER BY g, t.id";
    sqlx::query(sql)
        .bind(t1)
        .bind(t2)
        .execute(&w.e.worker)
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(200)).await;
    let (b, o) = (both.flush().await, one.flush().await);
    assert_eq!((b.len(), o.len()), (300, 150));
    let seq = |v: &Value| {
        v["id"]
            .as_str()
            .unwrap()
            .split_once('.')
            .unwrap()
            .1
            .parse::<u64>()
            .unwrap()
    };
    assert!(
        b.windows(2).all(|p| seq(&p[0]) + 1 == seq(&p[1])),
        "liên tục, đúng thứ tự"
    );
    assert!(
        b.windows(2)
            .all(|p| p[0]["channel_id"] != p[1]["channel_id"]),
        "đúng thứ tự xen kẽ lúc ghi"
    );
    assert!(
        o.windows(2).all(|p| seq(&p[0]) < seq(&p[1]))
            && o.iter().all(|v| v["channel_id"] == json!(ch2))
    );
}

/// Không đọc được DB để kiểm quyền ⇒ không phát bừa, cũng không im lặng: buộc tải lại rồi hoạt động tiếp.
#[tokio::test]
async fn unrenderable_events_force_resync_instead_of_silence() {
    let Some(w) = world(Default::default(), lim()).await else {
        return;
    };
    let t = w.topic(&w.a, "T").await;
    let mut b = w.on(&w.b).await;
    w.sql("ALTER FUNCTION chat_audience(uuid, bytea[], integer) RENAME TO tam")
        .await;
    w.say(&w.a, t, "không kiểm quyền được").await;
    assert_eq!(b.rx().await["type"], "resync_required");
    w.sql("ALTER FUNCTION tam(uuid, bytea[], integer) RENAME TO chat_audience")
        .await;
    w.say(&w.a, t, "sau").await;
    assert_eq!(b.rx().await["type"], "event");
}

/// T5: `mine` khác nhau theo người dù khung được dựng chung theo lớp.
#[tokio::test]
async fn reaction_events_carry_each_viewers_own_state() {
    let Some(w) = world(Default::default(), lim()).await else {
        return;
    };
    let t = w.topic(&w.a, "Lịch").await;
    let uid = w.say(&w.a, t, "chào").await["uid"]
        .as_str()
        .unwrap()
        .to_string();
    let (mut a, mut b, mut m) = (w.on(&w.a).await, w.on(&w.b).await, w.on(&w.m).await);
    let (mut o, _, _) = w.join(&w.out, None, &[w.ch]).await;
    let uri = |e: &str| format!("/api/chat-messages/{uid}/reactions/{e}");
    for (p, e) in [(&w.b, "like"), (&w.m, "like"), (&w.m, "eyes")] {
        assert_eq!(
            w.call("PUT", &uri(e), p, json!(null)).await.0,
            S::NO_CONTENT
        );
    }
    let mut got = vec![];
    for c in [&mut a, &mut b, &mut m] {
        let ev = c.flush().await;
        assert_eq!(ev.len(), 3);
        assert!(ev.iter().all(|v| v["event"] == "chat.message.changed"));
        let r = ev[2]["message"]["reactions"].clone();
        assert_eq!((&r[0]["count"], &r[1]["count"]), (&json!(2), &json!(1)));
        got.push((r[0]["mine"].clone(), r[1]["mine"].clone()));
    }
    assert_eq!(
        got,
        [(false, false), (true, false), (true, true)].map(|(x, y)| (json!(x), json!(y)))
    );
    assert!(o.flush().await.is_empty());
}

/// T8: người chưa đăng nhập (không có vé) chỉ giữ được phần chỗ của IP mình; xuất trình vé xong thì trả lại.
#[tokio::test]
async fn silent_connections_only_use_the_share_of_their_ip() {
    let rt = Config {
        hello_timeout: Duration::from_secs(20),
        ..Default::default()
    };
    let Some(mut w) = world(rt, lim()).await else {
        return;
    };
    let mut st = w.e.state.clone();
    st.ws_pending = community_api::ratelimit::PerKey::new(2);
    st.trust_proxy = false;
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    w.addr = l.local_addr().unwrap();
    let app =
        community_api::router(st).into_make_service_with_connect_info::<std::net::SocketAddr>();
    tokio::spawn(axum::serve(l, app).into_future());
    let _silent = w.raw(Some(ORIGIN)).await.unwrap();
    let real = w.on(&w.a).await; // đã có vé ⇒ không còn tính vào phần chờ
    let silent2 = w.raw(Some(ORIGIN)).await.unwrap();
    match w.raw(Some(ORIGIN)).await {
        Err(Error::Http(r)) => assert_eq!(r.status(), 503),
        x => panic!("phải bị từ chối: {:?}", x.is_ok()),
    }
    drop(silent2);
    let t0 = Instant::now();
    while w.raw(Some(ORIGIN)).await.is_err() {
        assert!(
            t0.elapsed() < Duration::from_secs(5),
            "chỗ phải được trả lại"
        );
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    drop(real);
}

/// T8: đăng ký hàng loạt kênh liên tục bị cắt sớm hơn khung thường; một lần đăng ký lớn thì không sao.
#[tokio::test]
async fn bulk_subscribe_is_charged_by_channel_count() {
    let Some(w) = world(Default::default(), lim()).await else {
        return;
    };
    let mut a = w.on(&w.a).await;
    let many: Vec<Uuid> = (0..199).map(|_| Uuid::now_v7()).chain([w.ch]).collect();
    a.tx(json!({"type":"subscribe","channel_ids":many})).await;
    let v = a.rx().await;
    assert_eq!(v["channel_ids"], json!([w.ch]), "{v}");
    assert_eq!(v["denied_channel_ids"].as_array().unwrap().len(), 199);
    // 11 mỗi khung, đột biến 40 ⇒ khung thứ tư (kể cả khung đầu) bị cắt.
    for _ in 0..3 {
        let m = json!({"type":"subscribe","channel_ids":many}).to_string();
        if a.s.send(Message::text(m)).await.is_err() {
            break;
        }
    }
    assert_eq!(a.closed().await, ws::close::RATE_LIMITED);
}
