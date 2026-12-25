#![allow(clippy::unwrap_used, clippy::expect_used)]
//! T1: chat REST qua HTTP + DB thật.
mod common;
use std::collections::{BTreeSet, HashMap};

use axum::{
    body::Body,
    http::{Request, StatusCode as S, header},
};
use common::*;
use community_api::Limits;
use serde_json::{Value, json};
use uuid::Uuid;

async fn call(
    e: &Env,
    m: &str,
    uri: &str,
    p: &Person,
    body: Option<Value>,
    idem: Option<&str>,
) -> (S, Value) {
    let mut b = Request::builder()
        .method(m)
        .uri(uri)
        .header("origin", ORIGIN)
        .header(header::COOKIE, &p.cookie);
    if let Some(k) = idem {
        b = b.header("idempotency-key", k);
    }
    let req = match body {
        Some(v) => b
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => b.body(Body::empty()).unwrap(),
    };
    let (st, _, t) = send(&e.app, req).await;
    (st, serde_json::from_str(&t).unwrap_or(Value::Null))
}
fn lim() -> Limits {
    Limits {
        create_content: (100_000, 3600),
        login_ip: (100_000, 60),
        vote: (100_000, 60),
        chat: (100_000, 60),
        search: (100_000, 60),
        write: (1_000_000, 60),
        upload: (1000, 60),
    }
}

struct W {
    e: Env,
    x: Uuid,
    a: Person,
    b: Person,
    ro: Person,
    m: Person,
    ad: Person,
    out: Person,
    ch: Uuid,
}
async fn world() -> Option<W> {
    let Some(e) = setup_with(lim()).await else {
        eprintln!("SKIPPED t1 tests: env not set");
        return None;
    };
    let (x, y) = (
        community(&e.seeder, "x").await,
        community(&e.seeder, "y").await,
    );
    let a = person(&e, "An", &[(x, "member", "full")]).await;
    let b = person(&e, "Binh", &[(x, "member", "full")]).await;
    let ro = person(&e, "Ro", &[(x, "member", "readonly")]).await;
    let m = person(&e, "Mod", &[(x, "moderator", "full")]).await;
    let ad = person(&e, "Admin", &[(x, "admin", "full")]).await;
    let out = person(&e, "Out", &[(y, "admin", "full")]).await;
    let ch: Uuid =
        sqlx::query_scalar("SELECT id FROM channels WHERE community_id=$1 AND slug='chung'")
            .bind(x)
            .fetch_one(&e.seeder)
            .await
            .unwrap();
    Some(W {
        e,
        x,
        a,
        b,
        ro,
        m,
        ad,
        out,
        ch,
    })
}
impl W {
    async fn topic(&self, p: &Person, title: &str) -> (Uuid, Value) {
        let (st, v) = call(
            &self.e,
            "POST",
            &format!("/api/channels/{}/chat-topics", self.ch),
            p,
            Some(json!({"title": title, "body_md": "mở đầu"})),
            None,
        )
        .await;
        assert_eq!(st, S::CREATED, "{v}");
        (v["topic_id"].as_str().unwrap().parse().unwrap(), v)
    }
    async fn say(&self, p: &Person, t: Uuid, body: &str) -> Value {
        let (st, v) = call(
            &self.e,
            "POST",
            &format!("/api/chat-topics/{t}/messages"),
            p,
            Some(json!({"body_md": body})),
            None,
        )
        .await;
        assert_eq!(st, S::CREATED, "{v}");
        v
    }
    async fn msgs(&self, p: &Person, t: Uuid, q: &str) -> Value {
        let (st, v) = call(
            &self.e,
            "GET",
            &format!("/api/chat-topics/{t}/messages{q}"),
            p,
            None,
            None,
        )
        .await;
        assert_eq!(st, S::OK, "{v}");
        v
    }
    async fn get(&self, p: &Person, uri: &str) -> (S, Value) {
        call(&self.e, "GET", uri, p, None, None).await
    }
    async fn total(&self, p: &Person) -> i64 {
        let n = self.get(p, "/api/chat/unread-count").await.1["unread_count"]
            .as_i64()
            .unwrap();
        assert_eq!(self.by_community(p, "messages").await.min(100), n);
        // Hộp "Tin nhắn" phải chỉ ra đủ số tin mà phong thư báo.
        let box_: i64 = self
            .chats(p)
            .await
            .iter()
            .map(|t| t["unread"].as_i64().unwrap())
            .sum();
        assert_eq!(box_.min(100), n);
        n
    }
    async fn chats(&self, p: &Person) -> Vec<Value> {
        let (st, v) = self.get(p, "/api/chat/inbox").await;
        assert_eq!(st, S::OK, "{v}");
        v.as_array().unwrap().clone()
    }
    /// Tổng của `/api/unread`: hai cách đếm viết riêng nên mọi test ở đây đều so chúng với nhau.
    async fn by_community(&self, p: &Person, what: &str) -> i64 {
        let v = self.get(p, "/api/unread").await.1;
        v.as_array()
            .unwrap()
            .iter()
            .map(|c| c[what].as_i64().unwrap())
            .sum()
    }
}

#[tokio::test]
async fn isolation_roles_private_and_archive() {
    let Some(w) = world().await else { return };
    let (t, first) = w.topic(&w.a, "Lịch học").await;
    let uid = first["uid"].as_str().unwrap();
    // Người ngoài (admin của community khác): MỌI endpoint đều 404, cùng lời gọi do thành viên chạy thì không 404.
    let ch = w.ch;
    let all: Vec<(&str, String, Option<Value>)> = vec![
        ("GET", format!("/api/communities/{}/channels", w.x), None),
        (
            "POST",
            format!("/api/communities/{}/channels", w.x),
            Some(json!({"slug":"moi","name":"Mới"})),
        ),
        (
            "PATCH",
            format!("/api/channels/{ch}"),
            Some(json!({"name":"Đổi"})),
        ),
        (
            "PUT",
            format!("/api/channels/{ch}/mute"),
            Some(json!({"muted":false})),
        ),
        ("GET", format!("/api/channels/{ch}/chat-topics"), None),
        (
            "POST",
            format!("/api/channels/{ch}/chat-topics"),
            Some(json!({"title":"t","body_md":"b"})),
        ),
        ("GET", format!("/api/chat-topics/{t}"), None),
        (
            "PATCH",
            format!("/api/chat-topics/{t}"),
            Some(json!({"resolved":false})),
        ),
        (
            "PUT",
            format!("/api/chat-topics/{t}/mute"),
            Some(json!({"muted":false})),
        ),
        (
            "PUT",
            format!("/api/chat-topics/{t}/read"),
            Some(json!({"last_read_message_id":0})),
        ),
        ("GET", format!("/api/chat-topics/{t}/messages"), None),
        (
            "POST",
            format!("/api/chat-topics/{t}/messages"),
            Some(json!({"body_md":"b"})),
        ),
        (
            "PATCH",
            format!("/api/chat-messages/{uid}"),
            Some(json!({"body_md":"b"})),
        ),
        ("DELETE", format!("/api/chat-messages/{uid}"), None),
        (
            "POST",
            format!("/api/flags/chat_message/{uid}"),
            Some(json!({"reason":"spam spam"})),
        ),
        (
            "POST",
            format!("/api/moderation/chat_message/{uid}"),
            Some(json!({"action":"remove","reason":"abc"})),
        ),
    ];
    for (m, u, b) in &all {
        let (st, v) = call(&w.e, m, u, &w.out, b.clone(), None).await;
        assert_eq!(st, S::NOT_FOUND, "{m} {u}: {v}");
        assert!(!v.to_string().contains("Lịch học"));
        let (st, _) = call(&w.e, m, u, &w.ad, b.clone(), None).await;
        assert!(
            st != S::NOT_FOUND && !st.is_server_error(),
            "đối chứng dương {m} {u}: {st}"
        );
    }
    assert_eq!(w.total(&w.out).await, 0);

    // Chỉ admin tạo/lưu trữ kênh; chỉ-đọc đọc được nhưng không gửi được.
    for p in [&w.a, &w.m] {
        let (st, _) = call(
            &w.e,
            "POST",
            &format!("/api/communities/{}/channels", w.x),
            p,
            Some(json!({"slug":"k","name":"K"})),
            None,
        )
        .await;
        assert_eq!(st, S::FORBIDDEN);
        let (st, _) = call(
            &w.e,
            "PATCH",
            &format!("/api/channels/{ch}"),
            p,
            Some(json!({"name":"K"})),
            None,
        )
        .await;
        assert_eq!(st, S::FORBIDDEN);
    }
    let (st, _) = call(
        &w.e,
        "POST",
        &format!("/api/communities/{}/channels", w.x),
        &w.ad,
        Some(json!({"slug":"moi","name":"Trùng"})),
        None,
    )
    .await;
    assert_eq!(st, S::CONFLICT);
    w.msgs(&w.ro, t, "").await;
    let (st, _) = call(
        &w.e,
        "POST",
        &format!("/api/chat-topics/{t}/messages"),
        &w.ro,
        Some(json!({"body_md":"x"})),
        None,
    )
    .await;
    assert_eq!(st, S::FORBIDDEN);
    let (st, _) = call(
        &w.e,
        "PUT",
        &format!("/api/chat-topics/{t}/read"),
        &w.ro,
        Some(json!({"last_read_message_id":1})),
        None,
    )
    .await;
    assert_eq!(st, S::OK, "chỉ-đọc vẫn đánh dấu đã đọc được");
    // Bị silence ⇒ không gửi/sửa được, vẫn đọc được.
    sqlx::query("INSERT INTO user_sanctions(user_id,community_id,kind,reason,created_by) VALUES ($1,$2,'silence','x',$3)").bind(w.b.id).bind(w.x).bind(w.m.id).execute(&w.e.seeder).await.unwrap();
    let (st, _) = call(
        &w.e,
        "POST",
        &format!("/api/chat-topics/{t}/messages"),
        &w.b,
        Some(json!({"body_md":"x"})),
        None,
    )
    .await;
    assert_eq!(st, S::FORBIDDEN);
    w.msgs(&w.b, t, "").await;

    // Lưu trữ: cần lý do, chặn gửi, có modlog.
    let uri = format!("/api/channels/{ch}");
    let (st, _) = call(
        &w.e,
        "PATCH",
        &uri,
        &w.ad,
        Some(json!({"archived":true})),
        None,
    )
    .await;
    assert_eq!(st, S::UNPROCESSABLE_ENTITY);
    let (st, v) = call(
        &w.e,
        "PATCH",
        &uri,
        &w.ad,
        Some(json!({"archived":true,"reason":"hết khóa"})),
        None,
    )
    .await;
    assert_eq!((st, &v["archived"]), (S::OK, &json!(true)));
    let (st, _) = call(
        &w.e,
        "POST",
        &format!("/api/chat-topics/{t}/messages"),
        &w.a,
        Some(json!({"body_md":"x"})),
        None,
    )
    .await;
    assert_eq!(st, S::CONFLICT);
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM modlog WHERE target_kind='channel' AND kind='close'",
    )
    .fetch_one(&w.e.seeder)
    .await
    .unwrap();
    assert_eq!(n, 1);
    call(
        &w.e,
        "PATCH",
        &uri,
        &w.ad,
        Some(json!({"archived":false,"reason":"mở lại"})),
        None,
    )
    .await;

    // Kênh private: thành viên thường 404; thành viên kênh và staff thấy.
    sqlx::query("UPDATE channels SET is_private = true WHERE id=$1")
        .bind(ch)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    sqlx::query("INSERT INTO channel_members VALUES ($1,$2)")
        .bind(ch)
        .bind(w.a.id)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    for (p, want) in [
        (&w.b, S::NOT_FOUND),
        (&w.ro, S::NOT_FOUND),
        (&w.a, S::OK),
        (&w.m, S::OK),
    ] {
        assert_eq!(
            w.get(p, &format!("/api/chat-topics/{t}/messages")).await.0,
            want
        );
        assert_eq!(
            w.get(p, &format!("/api/channels/{ch}/chat-topics")).await.0,
            want
        );
        let listed = w
            .get(p, &format!("/api/communities/{}/channels", w.x))
            .await
            .1
            .to_string()
            .contains(&ch.to_string());
        assert_eq!(listed, want == S::OK);
    }
}

#[tokio::test]
async fn losing_membership_takes_effect_on_next_request() {
    let Some(w) = world().await else { return };
    let (t, _) = w.topic(&w.a, "T").await;
    w.msgs(&w.b, t, "").await;
    assert_eq!(w.total(&w.b).await, 1);
    sqlx::query("UPDATE memberships SET valid_to = now() - interval '1 second' WHERE user_id=$1")
        .bind(w.b.id)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(
        w.get(&w.b, &format!("/api/chat-topics/{t}/messages"))
            .await
            .0,
        S::NOT_FOUND
    );
    let (st, _) = call(
        &w.e,
        "POST",
        &format!("/api/chat-topics/{t}/messages"),
        &w.b,
        Some(json!({"body_md":"x"})),
        None,
    )
    .await;
    assert_eq!(st, S::NOT_FOUND);
    assert_eq!(w.total(&w.b).await, 0);
}

#[tokio::test]
async fn idempotency_validation_and_paging() {
    let Some(w) = world().await else { return };
    let (t, _) = w.topic(&w.a, "T").await;
    let uri = format!("/api/chat-topics/{t}/messages");
    let body = json!({"body_md": "xin chào <script>alert(1)</script> **đậm**"});
    // 6 request song song cùng key ⇒ đúng một tin.
    let rs = futures(6, |_| {
        call(
            &w.e,
            "POST",
            &uri,
            &w.a,
            Some(body.clone()),
            Some("khoa-idem-1"),
        )
    })
    .await;
    let ids: BTreeSet<String> = rs
        .iter()
        .filter(|r| r.0.is_success())
        .map(|r| r.1["uid"].to_string())
        .collect();
    assert_eq!(ids.len(), 1, "{rs:?}");
    assert_eq!(rs.iter().filter(|r| r.0 == S::CREATED).count(), 1);
    let (st, _) = call(
        &w.e,
        "POST",
        &uri,
        &w.a,
        Some(json!({"body_md":"khác"})),
        Some("khoa-idem-1"),
    )
    .await;
    assert!(st.is_client_error());
    let v = w.msgs(&w.b, t, "").await;
    assert_eq!(v["items"].as_array().unwrap().len(), 2);
    let html = v["items"][1]["body_html"].as_str().unwrap();
    assert!(
        html.contains("<strong>đậm</strong>") && !html.contains("<script"),
        "{html}"
    );
    assert_eq!(
        v["items"][1]["body_md"],
        Value::Null,
        "nguồn chỉ trả cho tác giả"
    );
    for bad in [
        json!({"body_md":"  "}),
        json!({"body_md": "a".repeat(8001)}),
    ] {
        assert_eq!(
            call(&w.e, "POST", &uri, &w.a, Some(bad), None).await.0,
            S::UNPROCESSABLE_ENTITY
        );
    }
    assert_eq!(
        w.get(&w.a, &format!("{uri}?before=1&after=1")).await.0,
        S::UNPROCESSABLE_ENTITY
    );
    // Phân trang hai chiều phủ đúng và đủ.
    for i in 0..23 {
        w.say(&w.a, t, &format!("m{i}")).await;
    }
    let all: Vec<i64> = ids_of(&w.msgs(&w.b, t, "?limit=100").await);
    assert_eq!(all.len(), 25);
    assert!(all.is_sorted());
    let (mut fwd, mut cur) = (vec![], 0);
    loop {
        let v = w.msgs(&w.b, t, &format!("?after={cur}&limit=7")).await;
        fwd.extend(ids_of(&v));
        cur = *fwd.last().unwrap();
        if v["has_more"] == false {
            break;
        }
    }
    assert_eq!(fwd, all);
    let (mut back, mut q): (Vec<i64>, String) = (vec![], "?limit=7".into());
    loop {
        let v = w.msgs(&w.b, t, &q).await;
        let mut page = ids_of(&v);
        page.extend(back);
        back = page;
        q = format!("?limit=7&before={}", back[0]);
        if v["has_more"] == false {
            break;
        }
    }
    assert_eq!(back, all);
}
fn ids_of(v: &Value) -> Vec<i64> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| m["id"].as_i64().unwrap())
        .collect()
}
async fn futures<F: Future>(n: usize, f: impl Fn(usize) -> F) -> Vec<F::Output> {
    futures_util::future::join_all((0..n).map(f)).await
}

/// Người đọc theo con trỏ trong lúc 5 luồng gửi đồng thời: không được sót tin nào (id = thứ tự commit).
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn cursor_reader_never_misses_messages_under_concurrent_senders() {
    let Some(w) = world().await else { return };
    let (t, _) = w.topic(&w.a, "Đua").await;
    let total = 300;
    let uri = format!("/api/chat-topics/{t}/messages");
    let done = std::sync::atomic::AtomicBool::new(false);
    let (sent, seen) = tokio::join!(
        async {
            let r = futures(5, |k| {
                let (w, uri) = (&w, &uri);
                async move {
                    let mut out = vec![];
                    for i in 0..total / 5 {
                        let p = if k % 2 == 0 { &w.a } else { &w.b };
                        let (st, v) = call(
                            &w.e,
                            "POST",
                            uri,
                            p,
                            Some(json!({"body_md": format!("{k}-{i}")})),
                            None,
                        )
                        .await;
                        assert_eq!(st, S::CREATED, "{v}");
                        out.push(v["id"].as_i64().unwrap());
                    }
                    out
                }
            })
            .await;
            done.store(true, std::sync::atomic::Ordering::SeqCst);
            r.concat().into_iter().collect::<BTreeSet<_>>()
        },
        async {
            // Đọc thẳng bằng pool riêng để vòng đọc nhanh hơn vòng ghi (cùng câu hỏi "id > con trỏ" như API).
            let (mut seen, mut cur) = (BTreeSet::new(), 0i64);
            loop {
                let last = done.load(std::sync::atomic::Ordering::SeqCst);
                let rows: Vec<i64> = sqlx::query_scalar(
                    "SELECT id FROM chat_messages WHERE topic_id=$1 AND id>$2 ORDER BY id",
                )
                .bind(t)
                .bind(cur)
                .fetch_all(&w.e.seeder)
                .await
                .unwrap();
                if let Some(m) = rows.last() {
                    cur = *m;
                }
                seen.extend(rows);
                if last {
                    return seen;
                }
            }
        }
    );
    assert_eq!(sent.len(), total);
    let missed: Vec<_> = sent.difference(&seen).collect();
    assert!(missed.is_empty(), "sót {} tin: {missed:?}", missed.len());
}

/// Kiểm thử thuộc tính: chuỗi thao tác ngẫu nhiên, so API với mô hình tham chiếu sau mỗi bước.
#[tokio::test]
async fn unread_matches_model_property() {
    let Some(w) = world().await else { return };
    let mut seed: u64 = std::env::var("CHAT_SEED")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(20_261_222);
    println!("CHAT_SEED={seed}");
    let mut rnd = |n: u64| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        seed % n
    };
    let mut topics: Vec<Uuid> = vec![];
    for i in 0..3 {
        topics.push(w.topic(&w.a, &format!("T{i}")).await.0);
    }
    struct M {
        id: i64,
        uid: String,
        topic: usize,
        by_a: bool,
        alive: bool,
    }
    let mut model: Vec<M> = vec![];
    for (i, t) in topics.iter().enumerate() {
        for m in w.msgs(&w.a, *t, "").await["items"].as_array().unwrap() {
            model.push(M {
                id: m["id"].as_i64().unwrap(),
                uid: m["uid"].as_str().unwrap().into(),
                topic: i,
                by_a: true,
                alive: true,
            });
        }
    }
    let mut cur: HashMap<usize, i64> = HashMap::new();
    let mut muted = [false; 3];
    let mut ch_muted = false;
    for step in 0..150 {
        let i = rnd(3) as usize;
        match rnd(10) {
            0..=4 => {
                let by_a = rnd(3) > 0;
                let v = w.say(if by_a { &w.a } else { &w.b }, topics[i], "x").await;
                model.push(M {
                    id: v["id"].as_i64().unwrap(),
                    uid: v["uid"].as_str().unwrap().into(),
                    topic: i,
                    by_a,
                    alive: true,
                });
            }
            5 | 6 => {
                // Con trỏ tới một vị trí bất kỳ, kể cả lùi hoặc vượt cuối: phải chỉ-tiến và bị kẹp.
                let last = model
                    .iter()
                    .filter(|m| m.topic == i)
                    .map(|m| m.id)
                    .max()
                    .unwrap();
                let to = match rnd(4) {
                    0 => last + 1000,
                    1 => 0,
                    _ => model[rnd(model.len() as u64) as usize].id,
                };
                let (st, v) = call(
                    &w.e,
                    "PUT",
                    &format!("/api/chat-topics/{}/read", topics[i]),
                    &w.b,
                    Some(json!({"last_read_message_id": to})),
                    None,
                )
                .await;
                assert_eq!(st, S::OK, "{v}");
                let c = cur.entry(i).or_default();
                *c = (*c).max(to.min(last));
                assert_eq!(v["last_read_message_id"], json!(*c), "bước {step}");
            }
            7 => {
                let live: Vec<usize> = (0..model.len()).filter(|k| model[*k].alive).collect();
                let k = live[rnd(live.len() as u64) as usize];
                let p = if model[k].by_a { &w.a } else { &w.b };
                let (st, _) = call(
                    &w.e,
                    "DELETE",
                    &format!("/api/chat-messages/{}", model[k].uid),
                    p,
                    None,
                    None,
                )
                .await;
                assert_eq!(st, S::NO_CONTENT);
                model[k].alive = false;
            }
            8 => {
                muted[i] = rnd(2) == 0;
                call(
                    &w.e,
                    "PUT",
                    &format!("/api/chat-topics/{}/mute", topics[i]),
                    &w.b,
                    Some(json!({"muted": muted[i]})),
                    None,
                )
                .await;
            }
            _ => {
                ch_muted = rnd(2) == 0;
                call(
                    &w.e,
                    "PUT",
                    &format!("/api/channels/{}/mute", w.ch),
                    &w.b,
                    Some(json!({"muted": ch_muted})),
                    None,
                )
                .await;
            }
        }
        let want = |t: usize| {
            let c = cur.get(&t).copied().unwrap_or(0);
            model
                .iter()
                .filter(|m| m.topic == t && m.by_a && m.alive && m.id > c)
                .count()
                .min(100) as i64
        };
        for (k, t) in topics.iter().enumerate() {
            let v = w.get(&w.b, &format!("/api/chat-topics/{t}")).await.1;
            assert_eq!(v["unread"], json!(want(k)), "bước {step} topic {k}");
        }
        let unmuted: i64 = (0..3)
            .filter(|k| !muted[*k])
            .map(want)
            .sum::<i64>()
            .min(100);
        let chs = w
            .get(&w.b, &format!("/api/communities/{}/channels", w.x))
            .await
            .1;
        assert_eq!(chs[0]["unread"], json!(unmuted), "bước {step}");
        assert_eq!(
            w.total(&w.b).await,
            if ch_muted { 0 } else { unmuted },
            "bước {step} badge"
        );
    }
}

#[tokio::test]
async fn newcomer_history_is_not_unread_and_cap_is_100() {
    let Some(w) = world().await else { return };
    let (t, _) = w.topic(&w.a, "Cũ").await;
    for _ in 0..3 {
        w.say(&w.a, t, "cũ").await;
    }
    let n = person(&w.e, "Moi", &[(w.x, "member", "full")]).await;
    assert_eq!(
        w.total(&n).await,
        0,
        "lịch sử trước khi vào không tính là chưa đọc"
    );
    w.say(&w.a, t, "mới").await;
    assert_eq!(w.total(&n).await, 1);
    // Tắt/bật tiếng tạo hàng con trỏ = 0: không được biến lịch sử thành chưa đọc.
    for m in [true, false] {
        call(
            &w.e,
            "PUT",
            &format!("/api/chat-topics/{t}/mute"),
            &n,
            Some(json!({"muted": m})),
            None,
        )
        .await;
    }
    assert_eq!(w.total(&n).await, 1);
    for _ in 0..105 {
        w.say(&w.a, t, "x").await;
    }
    assert_eq!(w.total(&n).await, 100);
}

#[tokio::test]
async fn edit_window_delete_and_tombstones() {
    let Some(w) = world().await else { return };
    let (t, _) = w.topic(&w.a, "T").await;
    let m = w.say(&w.a, t, "bí mật ban đầu").await;
    let uri = format!("/api/chat-messages/{}", m["uid"].as_str().unwrap());
    let ed = |b: &str| Some(json!({"body_md": b}));
    // Không ai khác (kể cả staff) sửa được lời của tác giả.
    for p in [&w.b, &w.m, &w.ad] {
        assert_eq!(
            call(&w.e, "PATCH", &uri, p, ed("giả"), None).await.0,
            S::FORBIDDEN
        );
        assert_eq!(
            call(&w.e, "DELETE", &uri, p, None, None).await.0,
            S::FORBIDDEN
        );
    }
    let (st, v) = call(&w.e, "PATCH", &uri, &w.a, ed("đã *sửa*"), None).await;
    assert_eq!(
        (st, &v["edited"], &v["id"]),
        (S::OK, &json!(true), &m["id"])
    );
    let set_age = |s: i32| {
        sqlx::query("UPDATE chat_messages SET created_at = now() - make_interval(secs => $1) WHERE uid::text = $2").bind(f64::from(s)).bind(m["uid"].as_str().unwrap()).execute(&w.e.seeder)
    };
    set_age(14 * 60).await.unwrap();
    assert_eq!(
        call(&w.e, "PATCH", &uri, &w.a, ed("trong hạn"), None)
            .await
            .0,
        S::OK
    );
    set_age(15 * 60 + 1).await.unwrap();
    assert_eq!(
        call(&w.e, "PATCH", &uri, &w.a, ed("quá hạn"), None).await.0,
        S::CONFLICT
    );
    assert_eq!(
        call(&w.e, "DELETE", &uri, &w.a, None, None).await.0,
        S::NO_CONTENT
    );
    // Bia mộ: giữ chỗ (đồng bộ theo id) nhưng không lộ nội dung cho thành viên.
    let v = w.msgs(&w.b, t, "").await;
    assert_eq!(v["items"][1]["status"], "deleted");
    assert!(!v.to_string().contains("trong hạn"));
    // Đổi tên topic: người tạo hoặc staff.
    let tu = format!("/api/chat-topics/{t}");
    assert_eq!(
        call(&w.e, "PATCH", &tu, &w.b, Some(json!({"title":"x"})), None)
            .await
            .0,
        S::FORBIDDEN
    );
    let (st, v) = call(
        &w.e,
        "PATCH",
        &tu,
        &w.m,
        Some(json!({"title":"Mới","resolved":true})),
        None,
    )
    .await;
    assert_eq!(
        (st, &v["title"], &v["resolved"]),
        (S::OK, &json!("Mới"), &json!(true))
    );
}

#[tokio::test]
async fn moderation_flags_autohide_restore_and_notice() {
    let Some(w) = world().await else { return };
    let (t, _) = w.topic(&w.a, "Chủ đề").await;
    let m = w.say(&w.a, t, "nội dung xấu").await;
    let uid = m["uid"].as_str().unwrap().to_string();
    let c = person(&w.e, "C", &[(w.x, "member", "full")]).await;
    let d = person(&w.e, "D", &[(w.x, "member", "full")]).await;
    let flag = format!("/api/flags/chat_message/{uid}");
    assert_eq!(
        call(
            &w.e,
            "POST",
            &flag,
            &w.a,
            Some(json!({"reason":"tự báo cáo"})),
            None
        )
        .await
        .0,
        S::FORBIDDEN
    );
    for (i, p) in [&w.b, &c, &d].into_iter().enumerate() {
        assert!(
            w.msgs(&w.b, t, "")
                .await
                .to_string()
                .contains("nội dung xấu"),
            "chưa đủ ngưỡng ở lượt {i}"
        );
        assert_eq!(
            call(
                &w.e,
                "POST",
                &flag,
                p,
                Some(json!({"reason":"vi phạm"})),
                None
            )
            .await
            .0,
            S::NO_CONTENT
        );
    }
    let v = w.msgs(&w.b, t, "").await;
    assert!(!v.to_string().contains("nội dung xấu"), "phải tự ẩn");
    assert_eq!(v["items"][1]["status"], "hidden");
    assert!(
        w.msgs(&w.m, t, "")
            .await
            .to_string()
            .contains("nội dung xấu"),
        "staff vẫn thấy"
    );
    let q = w
        .get(&w.m, &format!("/api/communities/{}/review-queue", w.x))
        .await
        .1;
    let it = &q["items"][0];
    assert_eq!(
        (&it["target_kind"], &it["object_kind"], &it["flag_count"]),
        (&json!("chat_message"), &json!("chat_topic"), &json!(3))
    );
    assert_eq!(it["snapshot"], "Chủ đề\nnội dung xấu");
    // Staff khôi phục, rồi gỡ (bắt buộc lý do) — thành viên thường 403.
    let md = format!("/api/moderation/chat_message/{uid}");
    assert_eq!(
        call(
            &w.e,
            "POST",
            &md,
            &w.b,
            Some(json!({"action":"restore","reason":"abc"})),
            None
        )
        .await
        .0,
        S::NOT_FOUND,
        "tin ẩn: thành viên không thấy"
    );
    assert_eq!(
        call(
            &w.e,
            "POST",
            &md,
            &w.m,
            Some(json!({"action":"restore","reason":"ổn"})),
            None
        )
        .await
        .0,
        S::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(
            &w.e,
            "POST",
            &md,
            &w.m,
            Some(json!({"action":"restore","reason":"không sao"})),
            None
        )
        .await
        .0,
        S::NO_CONTENT
    );
    assert!(
        w.msgs(&w.b, t, "")
            .await
            .to_string()
            .contains("nội dung xấu")
    );
    assert_eq!(
        call(
            &w.e,
            "POST",
            &md,
            &w.b,
            Some(json!({"action":"remove","reason":"abc"})),
            None
        )
        .await
        .0,
        S::FORBIDDEN
    );
    assert_eq!(
        call(
            &w.e,
            "POST",
            &md,
            &w.m,
            Some(json!({"action":"remove","reason":"vi phạm"})),
            None
        )
        .await
        .0,
        S::NO_CONTENT
    );
    assert_eq!(w.msgs(&w.b, t, "").await["items"][1]["status"], "removed");
    let kinds: Vec<String> =
        sqlx::query_scalar("SELECT kind FROM modlog WHERE target_id=$1 ORDER BY id")
            .bind(&uid)
            .fetch_all(&w.e.seeder)
            .await
            .unwrap();
    assert_eq!(kinds, ["hide", "restore", "remove"]);
    // Tác giả nhận thông báo, đọc được danh sách (tiêu đề = tên topic chat).
    drain(&w.e).await;
    let n = w.get(&w.a, "/api/notifications").await.1;
    let types: Vec<&str> = n["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x["type"].as_str().unwrap())
        .collect();
    assert_eq!(
        types,
        ["moderated_remove", "moderated_restore", "moderated_hide"]
    );
    assert_eq!(
        (&n["items"][0]["object_kind"], &n["items"][0]["title"]),
        (&json!("chat_topic"), &json!("Chủ đề"))
    );
    // Kênh trở thành private với tác giả: danh sách thông báo không được vỡ và không lộ tên topic.
    sqlx::query("UPDATE channels SET is_private = true")
        .execute(&w.e.seeder)
        .await
        .unwrap();
    let (st, n) = w.get(&w.a, "/api/notifications").await;
    assert_eq!((st, &n["items"][0]["title"]), (S::OK, &json!("")));
}

#[tokio::test]
async fn premoderation_gives_new_id_on_approval() {
    let Some(w) = world().await else { return };
    let (t, _) = w.topic(&w.m, "Có sẵn").await;
    sqlx::query("UPDATE communities SET pre_moderation = true WHERE id=$1")
        .bind(w.x)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    let p = w.say(&w.a, t, "chờ duyệt nhé").await;
    assert_eq!(p["status"], "pending");
    let after = w.say(&w.m, t, "staff được miễn").await;
    assert_eq!(after["status"], "visible");
    // Người khác không thấy gì (kể cả bia mộ); tác giả và staff thấy.
    assert_eq!(
        w.msgs(&w.b, t, "").await["items"].as_array().unwrap().len(),
        2
    );
    assert_eq!(
        w.msgs(&w.a, t, "").await["items"].as_array().unwrap().len(),
        3
    );
    assert_eq!(
        call(
            &w.e,
            "DELETE",
            &format!("/api/chat-messages/{}", p["uid"].as_str().unwrap()),
            &w.a,
            None,
            None
        )
        .await
        .0,
        S::CONFLICT
    );
    // Topic mới có tin đầu chờ duyệt: tên topic cũng chưa lộ.
    let (nt, _) = w.topic(&w.a, "Tên chưa duyệt").await;
    assert_eq!(
        w.get(&w.b, &format!("/api/chat-topics/{nt}")).await.0,
        S::NOT_FOUND
    );
    assert!(
        !w.get(&w.b, &format!("/api/channels/{}/chat-topics", w.ch))
            .await
            .1
            .to_string()
            .contains("Tên chưa duyệt")
    );
    // B đọc hết, rồi staff duyệt cả hai ⇒ B phải thấy là CHƯA ĐỌC.
    call(
        &w.e,
        "PUT",
        &format!("/api/chat-topics/{t}/read"),
        &w.b,
        Some(json!({"last_read_message_id": after["id"]})),
        None,
    )
    .await;
    assert_eq!(w.total(&w.b).await, 0);
    let q = w
        .get(&w.m, &format!("/api/communities/{}/review-queue", w.x))
        .await
        .1;
    assert!(
        q.to_string().contains("Tên chưa duyệt"),
        "người duyệt phải thấy tên topic"
    );
    for it in q["items"].as_array().unwrap() {
        let (st, v) = call(
            &w.e,
            "POST",
            &format!("/api/review-items/{}/resolve", it["id"]),
            &w.m,
            Some(json!({"action":"approve"})),
            None,
        )
        .await;
        assert!(st.is_success(), "{v}");
    }
    assert_eq!(w.total(&w.b).await, 2);
    let ids = ids_of(&w.msgs(&w.b, t, "").await);
    assert!(ids[2] > after["id"].as_i64().unwrap());
    assert_eq!(
        w.get(&w.b, &format!("/api/chat-topics/{nt}")).await.0,
        S::OK
    );
}

#[tokio::test]
async fn chat_has_its_own_rate_limit() {
    let Some(e) = setup_with(Limits {
        chat: (3, 60),
        ..lim()
    })
    .await
    else {
        return;
    };
    let x = community(&e.seeder, "x").await;
    let a = person(&e, "A", &[(x, "member", "full")]).await;
    let ch: Uuid = sqlx::query_scalar("SELECT id FROM channels WHERE community_id=$1")
        .bind(x)
        .fetch_one(&e.seeder)
        .await
        .unwrap();
    let mut got = vec![];
    for _ in 0..4 {
        got.push(
            call(
                &e,
                "POST",
                &format!("/api/channels/{ch}/chat-topics"),
                &a,
                Some(json!({"title":"t","body_md":"b"})),
                None,
            )
            .await
            .0,
        );
    }
    assert_eq!(
        got,
        [S::CREATED, S::CREATED, S::CREATED, S::TOO_MANY_REQUESTS]
    );
}

/// Dòng xem trước trong danh sách topic không được lộ nội dung đã gỡ/xóa/chờ duyệt (kể cả với staff).
#[tokio::test]
async fn topic_preview_never_leaks_non_public_message() {
    let Some(w) = world().await else { return };
    let (t, _) = w.topic(&w.a, "T").await;
    let list = format!("/api/channels/{}/chat-topics", w.ch);
    let v = w.say(&w.a, t, "**Mật khẩu** là > `abc`").await;
    let uid = v["uid"].as_str().unwrap().to_owned();
    let (_, l) = call(&w.e, "GET", &list, &w.b, None, None).await;
    assert_eq!(l["items"][0]["last_author"], "An");
    assert_eq!(l["items"][0]["last_excerpt"], "Mật khẩu là abc");
    for status in ["pending", "hidden", "removed", "deleted"] {
        sqlx::query("UPDATE chat_messages SET status = $1 WHERE uid = $2::uuid")
            .bind(status)
            .bind(&uid)
            .execute(&w.e.worker)
            .await
            .unwrap();
        for p in [&w.b, &w.m, &w.a] {
            let (_, l) = call(&w.e, "GET", &list, p, None, None).await;
            assert_eq!(
                (
                    &l["items"][0]["last_author"],
                    &l["items"][0]["last_excerpt"]
                ),
                (&Value::Null, &Value::Null),
                "{status}"
            );
        }
    }
}

// ------------------------------------------------------------------- T5 ----

impl W {
    async fn react(&self, m: &str, p: &Person, uid: &Value, emoji: &str) -> S {
        let uri = format!(
            "/api/chat-messages/{}/reactions/{emoji}",
            uid.as_str().unwrap()
        );
        call(&self.e, m, &uri, p, None, None).await.0
    }
    async fn n(&self, sql: &str) -> i64 {
        sqlx::query_scalar(sql)
            .fetch_one(&self.e.seeder)
            .await
            .unwrap()
    }
    /// Thông báo của một người: (loại, tiêu đề, số gộp, đã đọc).
    async fn inbox(&self, p: &Person) -> Vec<(String, String, i64, bool)> {
        let v = self.get(p, "/api/notifications").await.1;
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|n| {
                (
                    n["type"].as_str().unwrap().into(),
                    n["title"].as_str().unwrap().into(),
                    n["count"].as_i64().unwrap(),
                    n["read"].as_bool().unwrap(),
                )
            })
            .collect()
    }
    async fn bell(&self, p: &Person) -> i64 {
        let n = self.get(p, "/api/notifications/unread-count").await.1["unread_count"]
            .as_i64()
            .unwrap();
        assert_eq!(self.by_community(p, "notifications").await, n);
        n
    }
}
fn at(p: &Person) -> String {
    format!("@[Tên](user:{})", p.id)
}
const CHANGED: &str = "SELECT count(*) FROM outbox WHERE event_type='chat.message.changed'";

#[tokio::test]
async fn reactions_are_idempotent_scoped_and_hidden_with_the_message() {
    let Some(w) = world().await else { return };
    let (t, first) = w.topic(&w.a, "Lịch học").await;
    let uid = &first["uid"];
    assert_eq!(first["reactions"], json!([]));

    // Gửi trùng (kể cả đồng thời) ⇒ một dòng, một sự kiện.
    let r = futures(8, |_| w.react("PUT", &w.a, uid, "like")).await;
    assert!(r.iter().all(|s| *s == S::NO_CONTENT), "{r:?}");
    assert_eq!(w.n("SELECT count(*) FROM chat_reactions").await, 1);
    assert_eq!(w.n(CHANGED).await, 1);
    for (p, e) in [(&w.b, "eyes"), (&w.b, "like"), (&w.m, "love")] {
        assert_eq!(w.react("PUT", p, uid, e).await, S::NO_CONTENT);
    }
    let seen = w.msgs(&w.b, t, "").await["items"][0]["reactions"].clone();
    assert_eq!(
        seen,
        json!([
            {"emoji":"like","count":2,"mine":true,"names":["An","Binh"]},
            {"emoji":"love","count":1,"mine":false,"names":["Mod"]},
            {"emoji":"eyes","count":1,"mine":true,"names":["Binh"]},
        ])
    );
    // Bỏ hai lần: lần sau không làm gì.
    let before = w.n(CHANGED).await;
    for _ in 0..2 {
        assert_eq!(w.react("DELETE", &w.b, uid, "like").await, S::NO_CONTENT);
    }
    assert_eq!(w.n(CHANGED).await, before + 1);

    // Quyền và kiểm tra đầu vào.
    assert_eq!(
        w.react("PUT", &w.a, uid, "💥").await,
        S::UNPROCESSABLE_ENTITY,
        "ngoài danh sách"
    );
    for m in ["PUT", "DELETE"] {
        assert_eq!(w.react(m, &w.out, uid, "like").await, S::NOT_FOUND);
        assert_eq!(w.react(m, &w.ro, uid, "like").await, S::FORBIDDEN);
    }

    // Tin bị gỡ: không ai còn thấy reaction, không thả thêm được; khôi phục thì có lại.
    let mo = format!("/api/moderation/chat_message/{}", uid.as_str().unwrap());
    let act = |a: &'static str| json!({"action": a, "reason": "lý do thử"});
    let (st, v) = call(&w.e, "POST", &mo, &w.m, Some(act("remove")), None).await;
    assert!(st.is_success(), "{v}");
    for p in [&w.a, &w.b, &w.m] {
        assert_eq!(
            w.msgs(p, t, "").await["items"][0]["reactions"],
            json!([]),
            "{}",
            p.id
        );
    }
    assert_eq!(w.react("PUT", &w.m, uid, "like").await, S::CONFLICT);
    assert_eq!(w.react("PUT", &w.b, uid, "like").await, S::NOT_FOUND);
    call(&w.e, "POST", &mo, &w.m, Some(act("restore")), None).await;
    let back = w.msgs(&w.a, t, "").await["items"][0]["reactions"].clone();
    assert_eq!(back.as_array().unwrap().len(), 3, "{back}");

    // Kênh lưu trữ: đóng băng.
    let (st, _) = call(
        &w.e,
        "PATCH",
        &format!("/api/channels/{}", w.ch),
        &w.ad,
        Some(json!({"archived":true,"reason":"hết khóa"})),
        None,
    )
    .await;
    assert_eq!(st, S::OK);
    assert_eq!(w.react("PUT", &w.b, uid, "thanks").await, S::CONFLICT);
}

#[tokio::test]
async fn chat_mentions_notify_only_people_who_can_read_the_channel() {
    let Some(w) = world().await else { return };
    let (t, _) = w.topic(&w.a, "Lịch học").await;
    let everyone = [&w.a, &w.b, &w.ro, &w.m, &w.out];
    let body = everyone.map(at).join(" ");

    w.say(&w.a, t, "không nhắc ai").await;
    w.say(&w.a, t, &body).await;
    drain(&w.e).await;
    let one = |n| vec![("mention".to_string(), "Lịch học".to_string(), n, false)];
    for p in [&w.b, &w.ro, &w.m] {
        assert_eq!(w.inbox(p).await, one(1));
    }
    for p in [&w.a, &w.out] {
        assert_eq!(w.inbox(p).await, vec![], "người gửi và người ngoài");
    }
    let v = w.get(&w.b, "/api/chat-topics/".to_string().as_str()).await;
    assert_eq!(v.0, S::NOT_FOUND);
    // Xem trước trong danh sách không lộ cú pháp.
    let l = w
        .get(&w.b, &format!("/api/channels/{}/chat-topics", w.ch))
        .await
        .1;
    assert_eq!(l["items"][0]["last_excerpt"], "@Tên @Tên @Tên @Tên @Tên");

    // Nhắc tiếp khi chưa đọc ⇒ gộp. Đọc tới giữa chừng thì chưa tính là đã đọc.
    let m2 = w.say(&w.a, t, &at(&w.b)).await;
    let m3 = w.say(&w.a, t, &at(&w.b)).await;
    drain(&w.e).await;
    assert_eq!((w.inbox(&w.b).await, w.bell(&w.b).await), (one(3), 1));
    let read = |id: Value| {
        let uri = format!("/api/chat-topics/{t}/read");
        let w = &w;
        async move {
            call(
                &w.e,
                "PUT",
                &uri,
                &w.b,
                Some(json!({"last_read_message_id": id})),
                None,
            )
            .await
        }
    };
    read(m2["id"].clone()).await;
    assert_eq!(w.bell(&w.b).await, 1);
    read(m3["id"].clone()).await;
    assert_eq!(w.bell(&w.b).await, 0);
    assert_eq!(w.bell(&w.m).await, 1, "người khác không bị ảnh hưởng");
    // Đã đọc tin trước khi worker chạy ⇒ không báo nữa.
    let m4 = w.say(&w.a, t, &at(&w.b)).await;
    read(m4["id"].clone()).await;
    drain(&w.e).await;
    assert_eq!(w.bell(&w.b).await, 0);

    // Tin bị xóa trước khi worker chạy, tắt tiếng chủ đề, tắt tiếng kênh ⇒ không báo.
    let m5 = w.say(&w.a, t, &at(&w.b)).await;
    let del = format!("/api/chat-messages/{}", m5["uid"].as_str().unwrap());
    call(&w.e, "DELETE", &del, &w.a, None, None).await;
    drain(&w.e).await;
    assert_eq!(w.bell(&w.b).await, 0);
    for uri in [
        format!("/api/chat-topics/{t}/mute"),
        format!("/api/channels/{}/mute", w.ch),
    ] {
        for (muted, want) in [(true, 0), (false, 1)] {
            call(&w.e, "PUT", &uri, &w.b, Some(json!({"muted": muted})), None).await;
            let m = w.say(&w.a, t, &at(&w.b)).await;
            drain(&w.e).await;
            assert_eq!(w.bell(&w.b).await, want, "{uri} {muted}");
            read(m["id"].clone()).await;
        }
    }

    // Kênh riêng tư: chỉ thành viên kênh và điều hành viên. Rời kênh ⇒ thông báo cũ biến mất.
    w.say(&w.a, t, &body).await;
    sqlx::query("UPDATE channels SET is_private = true WHERE id=$1")
        .bind(w.ch)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    sqlx::query("INSERT INTO channel_members VALUES ($1,$2)")
        .bind(w.ch)
        .bind(w.b.id)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    let had = w.n("SELECT count(*) FROM notifications").await;
    drain(&w.e).await;
    assert_eq!(w.bell(&w.b).await, 1);
    assert_eq!(w.bell(&w.m).await, 1);
    assert_eq!(
        (w.inbox(&w.ro).await, w.bell(&w.ro).await),
        (vec![], 0),
        "không đọc được kênh nữa"
    );
    // ro không được cộng thêm: chỉ b có dòng mới, m được gộp.
    assert_eq!(w.n("SELECT count(*) FROM notifications").await, had + 1);
    sqlx::query("DELETE FROM channel_members")
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!((w.inbox(&w.b).await, w.bell(&w.b).await), (vec![], 0));
    assert_eq!(
        w.n("SELECT count(*) FROM outbox WHERE attempts > 0").await,
        0
    );
}

#[tokio::test]
async fn mention_in_pending_message_waits_for_approval() {
    let Some(w) = world().await else { return };
    let (t, _) = w.topic(&w.a, "Lịch học").await;
    sqlx::query("UPDATE communities SET pre_moderation = true")
        .execute(&w.e.seeder)
        .await
        .unwrap();
    let p = w.say(&w.a, t, &at(&w.b)).await;
    assert_eq!(p["status"], "pending");
    drain(&w.e).await;
    assert_eq!(w.bell(&w.b).await, 0);
    // Chưa công khai ⇒ chưa thả reaction được (id sẽ đổi khi duyệt), kể cả tác giả và điều hành viên.
    assert_eq!(w.react("PUT", &w.a, &p["uid"], "like").await, S::CONFLICT);
    assert_eq!(w.react("PUT", &w.b, &p["uid"], "like").await, S::NOT_FOUND);
    let q = w
        .get(&w.m, &format!("/api/communities/{}/review-queue", w.x))
        .await
        .1;
    let (st, v) = call(
        &w.e,
        "POST",
        &format!("/api/review-items/{}/resolve", q["items"][0]["id"]),
        &w.m,
        Some(json!({"action":"approve"})),
        None,
    )
    .await;
    assert!(st.is_success(), "{v}");
    drain(&w.e).await;
    assert_eq!(w.bell(&w.b).await, 1);
    assert_eq!(w.react("PUT", &w.b, &p["uid"], "like").await, S::NO_CONTENT);
}

#[tokio::test]
async fn inbox_points_to_every_unread_conversation_then_recent_ones() {
    let Some(w) = world().await else { return };
    let titles = async |p: &Person| -> Vec<(String, i64)> {
        w.chats(p)
            .await
            .iter()
            .map(|t| {
                (
                    t["title"].as_str().unwrap().to_owned(),
                    t["unread"].as_i64().unwrap(),
                )
            })
            .collect()
    };
    let (old, _) = w.topic(&w.a, "Đã đọc").await;
    let (t1, _) = w.topic(&w.a, "Lịch học").await;
    let (t2, _) = w.topic(&w.a, "Bài tập").await;
    let read = async |p: &Person, t: Uuid| {
        let uri = format!("/api/chat-topics/{t}/read");
        let body = json!({"last_read_message_id": 1_000_000});
        assert_eq!(call(&w.e, "PUT", &uri, p, Some(body), None).await.0, S::OK);
    };
    read(&w.b, old).await;
    let row = |t: &str, n| (t.to_owned(), n);
    // Chưa đọc trước, mới nhất trên cùng; cuộc đã đọc xếp sau dù ở đâu.
    let want = [row("Bài tập", 1), row("Lịch học", 1), row("Đã đọc", 0)];
    assert_eq!(titles(&w.b).await, want);
    let first = &w.chats(&w.b).await[0];
    assert_eq!(first["channel_name"], "Chung");
    assert_eq!(first["community_id"], json!(w.x));
    assert_eq!(first["last_author"], "An");
    assert_eq!(first["last_excerpt"], "mở đầu");
    read(&w.b, t2).await;
    assert_eq!(titles(&w.b).await[0], row("Lịch học", 1));
    // Người tạo không có gì chưa đọc; người ngoài không thấy gì.
    assert!(titles(&w.a).await.iter().all(|t| t.1 == 0));
    assert!(w.chats(&w.out).await.is_empty());
    // Tắt tiếng thì không nằm trong hộp, như số trên phong thư.
    let uri = format!("/api/chat-topics/{t1}/mute");
    let st = call(&w.e, "PUT", &uri, &w.b, Some(json!({"muted": true})), None);
    assert_eq!(st.await.0, S::OK);
    assert_eq!(w.total(&w.b).await, 0);
    assert_eq!(titles(&w.b).await.len(), 2);
    // Kênh riêng tư: thành viên thường mất hết, điều hành viên vẫn thấy.
    sqlx::query("UPDATE channels SET is_private = true WHERE id=$1")
        .bind(w.ch)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert!(w.chats(&w.b).await.is_empty());
    assert_eq!(w.chats(&w.m).await.len(), 3);
}
