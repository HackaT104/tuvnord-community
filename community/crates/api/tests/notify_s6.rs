#![allow(clippy::unwrap_used, clippy::expect_used)]
//! S6: thông báo (outbox → worker), gộp, mention, mức theo dõi, quyền lúc tạo và lúc đọc, idempotency.
mod common;
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use common::*;
use community_api::Limits;
use serde_json::{Value, json};
use uuid::Uuid;

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    p: Option<&Person>,
    body: Option<Value>,
) -> (StatusCode, Value) {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header("origin", ORIGIN);
    if let Some(p) = p {
        b = b.header(header::COOKIE, &p.cookie);
    }
    let req = match body {
        Some(v) => b
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string()))
            .unwrap(),
        None => b.body(Body::empty()).unwrap(),
    };
    let (st, _, text) = send(app, req).await;
    (st, serde_json::from_str(&text).unwrap_or(Value::Null))
}
fn uid(v: &Value) -> Uuid {
    v["id"].as_str().unwrap().parse().unwrap()
}

struct W {
    e: Env,
    x: Uuid,
    y: Uuid,
    a: Person, // tác giả câu hỏi
    b: Person, // người trả lời
    c: Person,
    ad: Person,
    out: Person,
}

async fn world() -> Option<W> {
    let e = setup_with(Limits {
        create_content: (10_000, 3600),
        login_ip: (10_000, 60),
        vote: (10_000, 60),
        chat: (10_000, 60),
        search: (10_000, 60),
        write: (1_000_000, 60),
        upload: (1000, 60),
    })
    .await?;
    let (x, y) = (
        community(&e.seeder, "x").await,
        community(&e.seeder, "y").await,
    );
    let a = person(&e, "Nguyễn Văn An", &[(x, "member", "full")]).await;
    let b = person(&e, "Trần Thị Bình", &[(x, "member", "full")]).await;
    let c = person(&e, "Lê Công", &[(x, "member", "full")]).await;
    let ad = person(&e, "Admin", &[(x, "admin", "full")]).await;
    let out = person(&e, "Out", &[(y, "member", "full")]).await;
    Some(W {
        e,
        x,
        y,
        a,
        b,
        c,
        ad,
        out,
    })
}

impl W {
    async fn ask(&self, p: &Person, title: &str) -> Uuid {
        let (st, q) = call(
            &self.e.app,
            "POST",
            &format!("/api/communities/{}/questions", self.x),
            Some(p),
            Some(json!({"title": title, "body_md": "Nội dung đủ dài để hợp lệ."})),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED, "{q}");
        uid(&q)
    }
    async fn answer(&self, p: &Person, q: Uuid, body: &str) -> Uuid {
        let (st, a) = call(
            &self.e.app,
            "POST",
            &format!("/api/questions/{q}/answers"),
            Some(p),
            Some(json!({"body_md": body})),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED, "{a}");
        uid(&a)
    }
    async fn comment(&self, p: &Person, q: Uuid, body: &str) -> Uuid {
        let (st, c) = call(
            &self.e.app,
            "POST",
            &format!("/api/questions/{q}/comments"),
            Some(p),
            Some(json!({"body": body})),
        )
        .await;
        assert_eq!(st, StatusCode::CREATED, "{c}");
        uid(&c)
    }
    async fn inbox(&self, p: &Person) -> Value {
        let (st, v) = call(&self.e.app, "GET", "/api/notifications", Some(p), None).await;
        assert_eq!(st, StatusCode::OK, "{v}");
        // Hai cách đếm viết riêng (notify.rs và migration 0020) phải luôn bằng nhau.
        let by = call(&self.e.app, "GET", "/api/unread", Some(p), None)
            .await
            .1;
        let sum: i64 = by
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["notifications"].as_i64().unwrap())
            .sum();
        assert_eq!(v["unread_count"], sum, "{by}");
        v
    }
    async fn types(&self, p: &Person) -> Vec<String> {
        self.inbox(p).await["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["type"].as_str().unwrap().to_string())
            .collect()
    }
    async fn rows(&self, p: &Person) -> i64 {
        sqlx::query_scalar("SELECT count(*) FROM notifications WHERE user_id=$1")
            .bind(p.id)
            .fetch_one(&self.e.seeder)
            .await
            .unwrap()
    }
    async fn watch(&self, p: &Person, kind: &str, id: Uuid, level: &str) -> StatusCode {
        call(
            &self.e.app,
            "PUT",
            &format!("/api/watches/{kind}/{id}"),
            Some(p),
            Some(json!({"level": level})),
        )
        .await
        .0
    }
}

fn mention(name: &str, p: &Person) -> String {
    format!("@[{name}](user:{})", p.id)
}

#[tokio::test]
async fn answer_comment_accept_collapse_and_read() {
    let Some(w) = world().await else { return };
    let q = w
        .ask(&w.a, "Quy trình kiểm toán nội bộ gồm bước nào?")
        .await;
    // Chưa chạy worker ⇒ chưa có thông báo (sự kiện nằm trong outbox, không mất).
    let ans1 = w
        .answer(&w.b, q, "Bước một là lập kế hoạch kiểm toán.")
        .await;
    assert_eq!(w.inbox(&w.a).await["items"].as_array().unwrap().len(), 0);
    drain(&w.e).await;
    let inbox = w.inbox(&w.a).await;
    assert_eq!(inbox["unread_count"], 1);
    let n = &inbox["items"][0];
    assert_eq!(
        (
            n["type"].as_str(),
            n["count"].as_i64(),
            n["actor_name"].as_str()
        ),
        (Some("answer"), Some(1), Some("Trần Thị Bình"))
    );
    assert_eq!(n["object_kind"], "question");
    assert_eq!(n["object_id"], q.to_string());
    assert_eq!(n["title"], "Quy trình kiểm toán nội bộ gồm bước nào?");
    // Tác nhân không tự nhận thông báo của chính mình — kể cả khi là tác giả câu hỏi tự trả lời/bình luận và đang theo dõi nó.
    assert_eq!(w.rows(&w.b).await, 0);
    let own = w.ask(&w.c, "Câu hỏi tự hỏi tự đáp của tôi").await;
    assert_eq!(
        w.watch(&w.c, "question", own, "watching").await,
        StatusCode::OK
    );
    w.answer(&w.c, own, "Tự trả lời câu hỏi của chính mình.")
        .await;
    w.comment(&w.c, own, "Tự bình luận vào câu hỏi của mình.")
        .await;
    drain(&w.e).await;
    assert_eq!(w.rows(&w.c).await, 0, "không tự thông báo");

    // Gộp: thêm 2 câu trả lời chưa đọc ⇒ vẫn 1 dòng, count = 3.
    w.answer(&w.c, q, "Bước hai là thu thập bằng chứng.").await;
    w.answer(&w.ad, q, "Bước ba là lập báo cáo kiểm toán.")
        .await;
    drain(&w.e).await;
    let inbox = w.inbox(&w.a).await;
    assert_eq!(inbox["items"].as_array().unwrap().len(), 1);
    assert_eq!(inbox["items"][0]["count"], 3);

    // Đã đọc rồi thì thông báo mới là dòng mới.
    let nid = inbox["items"][0]["id"].as_i64().unwrap();
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &format!("/api/notifications/{nid}/read"),
            Some(&w.a),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &format!("/api/notifications/{nid}/read"),
            Some(&w.a),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT,
        "idempotent"
    );
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            "/api/notifications/unread-count",
            Some(&w.a),
            None
        )
        .await
        .1["unread_count"],
        0
    );
    w.answer(&w.out_member().await, q, "Thêm một góc nhìn thực tế.")
        .await;
    drain(&w.e).await;
    let inbox = w.inbox(&w.a).await;
    assert_eq!(inbox["items"].as_array().unwrap().len(), 2);
    assert_eq!(
        (
            inbox["items"][0]["read"].as_bool(),
            inbox["items"][0]["count"].as_i64()
        ),
        (Some(false), Some(1))
    );
    assert_eq!(inbox["unread_count"], 1);
    let (st, _) = call(
        &w.e.app,
        "GET",
        "/api/notifications?unread=true",
        Some(&w.a),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);

    // Bình luận vào CÂU TRẢ LỜI của b ⇒ b nhận "comment"; accept ⇒ b nhận "accepted" (mạnh hơn nên là loại hiện tại của dòng mới).
    let (st, cm) = call(
        &w.e.app,
        "POST",
        &format!("/api/answers/{ans1}/comments"),
        Some(&w.c),
        Some(json!({"body": "Cảm ơn bạn, rất rõ ràng."})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{cm}");
    let (st, r) = call(
        &w.e.app,
        "PUT",
        &format!("/api/questions/{q}/accepted-answer"),
        Some(&w.a),
        Some(json!({"answer_id": ans1})),
    )
    .await;
    assert!(st.is_success(), "{r}");
    drain(&w.e).await;
    let mut t = w.types(&w.b).await;
    t.sort();
    assert_eq!(t, vec!["accepted", "comment"]);
    // Phân trang cursor
    let (_, p1) = call(
        &w.e.app,
        "GET",
        "/api/notifications?limit=1",
        Some(&w.a),
        None,
    )
    .await;
    assert_eq!(p1["items"].as_array().unwrap().len(), 1);
    let nb = p1["next_before"].as_i64().unwrap();
    let (_, p2) = call(
        &w.e.app,
        "GET",
        &format!("/api/notifications?limit=5&before={nb}"),
        Some(&w.a),
        None,
    )
    .await;
    assert_eq!(p2["items"].as_array().unwrap().len(), 1);
    assert!(p2["next_before"].is_null());
    // read-all
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            "/api/notifications/read-all",
            Some(&w.a),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            "/api/notifications/unread-count",
            Some(&w.a),
            None
        )
        .await
        .1["unread_count"],
        0
    );
}

impl W {
    /// Thành viên bổ sung (khác a,b,c,ad) trong community x.
    async fn out_member(&self) -> Person {
        person(&self.e, "Phạm Dũng", &[(self.x, "member", "full")]).await
    }
}

#[tokio::test]
async fn mentions_respect_membership_suspension_and_precedence() {
    let Some(w) = world().await else { return };
    let ro = person(&w.e, "Đỗ Readonly", &[(w.x, "member", "readonly")]).await;
    let susp = person(&w.e, "Bị Đình Chỉ", &[(w.x, "member", "full")]).await;
    let expired = person(&w.e, "Hết Hạn", &[(w.x, "member", "full")]).await;
    sqlx::query("INSERT INTO user_sanctions(user_id, community_id, kind, reason, created_by) VALUES ($1,$2,'suspend','test',$3)").bind(susp.id).bind(w.x).bind(w.ad.id).execute(&w.e.seeder).await.unwrap();
    sqlx::query("UPDATE memberships SET valid_to = now() - interval '1 day' WHERE user_id=$1")
        .bind(expired.id)
        .execute(&w.e.seeder)
        .await
        .unwrap();

    let q = w.ask(&w.a, "Câu hỏi để thử nhắc tên người dùng").await;
    let body = format!(
        "Nhờ {} {} {} {} {} xem giúp, cả tôi {}.",
        mention("Lê Công", &w.c),
        mention("RO", &ro),
        mention("Out", &w.out),
        mention("S", &susp),
        mention("E", &expired),
        mention("An", &w.b)
    );
    w.comment(&w.b, q, &body).await;
    drain(&w.e).await;
    assert_eq!(w.types(&w.c).await, vec!["mention"]);
    assert_eq!(
        w.types(&ro).await,
        vec!["mention"],
        "readonly vẫn được đọc ⇒ nhận"
    );
    for (n, p) in [
        ("người ngoài community", &w.out),
        ("bị suspend", &susp),
        ("hết hạn membership", &expired),
        ("tự nhắc chính mình", &w.b),
    ] {
        assert_eq!(w.rows(p).await, 0, "{n} không được nhận");
    }
    // a là tác giả câu hỏi (comment) ⇒ "comment"; nếu a ĐƯỢC NHẮC trong cùng bình luận ⇒ chỉ MỘT thông báo, loại mạnh nhất = mention.
    assert_eq!(w.types(&w.a).await, vec!["comment"]);
    w.comment(
        &w.b,
        q,
        &format!("Gửi {} chi tiết thêm.", mention("An", &w.a)),
    )
    .await;
    drain(&w.e).await;
    let t = w.types(&w.a).await;
    assert_eq!(t.len(), 2, "một thông báo/sự kiện: {t:?}");
    assert!(t.contains(&"mention".to_string()));
    // UUID rác / không tồn tại không gây lỗi và không tạo thông báo.
    w.comment(
        &w.b,
        q,
        "Nhắc @[Ma](user:00000000-0000-0000-0000-000000000000) thử.",
    )
    .await;
    drain(&w.e).await;
    let failed: i64 = sqlx::query_scalar("SELECT count(*) FROM outbox WHERE attempts > 0")
        .fetch_one(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(failed, 0);
}

#[tokio::test]
async fn watch_levels_and_validation() {
    let Some(w) = world().await else { return };
    let ad_tag = call(
        &w.e.app,
        "POST",
        &format!("/api/communities/{}/tags", w.x),
        Some(&w.ad),
        Some(json!({"slug": "iso", "name": "ISO"})),
    )
    .await
    .1;
    let tag = uid(&ad_tag);
    // Theo dõi community & tag: c theo dõi community, b theo dõi tag.
    assert_eq!(
        w.watch(&w.c, "community", w.x, "watching").await,
        StatusCode::OK
    );
    assert_eq!(w.watch(&w.b, "tag", tag, "watching").await, StatusCode::OK);
    let (st, q) = call(&w.e.app, "POST", &format!("/api/communities/{}/questions", w.x), Some(&w.a), Some(json!({"title": "Câu hỏi có gắn thẻ ISO", "body_md": "Nội dung đủ dài để hợp lệ.", "tags": ["iso"]}))).await;
    assert_eq!(st, StatusCode::CREATED, "{q}");
    let qid = uid(&q);
    drain(&w.e).await;
    assert_eq!(w.types(&w.c).await, vec!["new_question"]);
    assert_eq!(w.types(&w.b).await, vec!["new_question"]);
    assert_eq!(
        w.rows(&w.ad).await,
        0,
        "mặc định regular: không nhận câu hỏi mới của người khác"
    );

    // Theo dõi câu hỏi ⇒ nhận câu trả lời; tắt tiếng ⇒ KHÔNG nhận, kể cả với tác giả câu hỏi.
    assert_eq!(
        w.watch(&w.ad, "question", qid, "watching").await,
        StatusCode::OK
    );
    assert_eq!(
        w.watch(&w.a, "question", qid, "muted").await,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            &format!("/api/watches/question/{qid}"),
            Some(&w.a),
            None
        )
        .await
        .1["level"],
        "muted"
    );
    w.answer(&w.b, qid, "Câu trả lời cho câu hỏi có thẻ.").await;
    drain(&w.e).await;
    assert_eq!(w.types(&w.ad).await, vec!["watched"]);
    assert_eq!(w.rows(&w.a).await, 0, "tác giả đã tắt tiếng");
    // Bỏ tắt tiếng (regular) ⇒ nhận lại.
    assert_eq!(
        w.watch(&w.a, "question", qid, "regular").await,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            &format!("/api/watches/question/{qid}"),
            Some(&w.a),
            None
        )
        .await
        .1["level"],
        "regular"
    );
    w.answer(&w.c, qid, "Một câu trả lời nữa cho câu hỏi.")
        .await;
    drain(&w.e).await;
    assert_eq!(w.types(&w.a).await, vec!["answer"]);
    // Tắt tiếng cả community chặn cả mention.
    assert_eq!(
        w.watch(&w.c, "community", w.x, "muted").await,
        StatusCode::OK
    );
    w.comment(&w.b, qid, &format!("Nhờ {} xem.", mention("C", &w.c)))
        .await;
    drain(&w.e).await;
    assert_eq!(
        w.types(&w.c).await,
        vec!["new_question"],
        "không có thông báo mới sau khi mute community"
    );

    // Không đọc được đối tượng ⇒ 404 (không dò được ID); level/kind sai ⇒ 422.
    assert_eq!(
        w.watch(&w.out, "question", qid, "watching").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.watch(&w.out, "community", w.x, "watching").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.watch(&w.out, "tag", tag, "watching").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            &format!("/api/watches/question/{qid}"),
            Some(&w.out),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.watch(&w.a, "question", qid, "loud").await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        w.watch(&w.a, "planet", qid, "muted").await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM watches WHERE user_id=$1")
        .bind(w.out.id)
        .fetch_one(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(n, 0);
    assert_eq!(
        call(&w.e.app, "GET", "/api/notifications", None, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn no_notification_for_hidden_content_or_lost_access() {
    let Some(w) = world().await else { return };
    let q = w.ask(&w.a, "Câu hỏi để thử mất quyền truy cập").await;
    // 1) Câu trả lời pending/hidden ⇒ không thông báo ai.
    let ans = w
        .answer(&w.b, q, "Câu trả lời sẽ bị ẩn trước khi worker chạy.")
        .await;
    sqlx::query("UPDATE answers SET status='hidden' WHERE id=$1")
        .bind(ans)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    drain(&w.e).await;
    assert_eq!(w.rows(&w.a).await, 0);
    // 2) Mất quyền TRƯỚC khi worker chạy: a hết hạn membership.
    w.answer(&w.b, q, "Câu trả lời hợp lệ nhưng người hỏi đã mất quyền.")
        .await;
    sqlx::query("UPDATE memberships SET valid_to = now() - interval '1 hour' WHERE user_id=$1")
        .bind(w.a.id)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    drain(&w.e).await;
    assert_eq!(w.rows(&w.a).await, 0, "mất quyền ⇒ không tạo thông báo");
    // 3) Mất quyền SAU khi đã có thông báo: khôi phục, tạo thông báo, rồi bị suspend ⇒ list/unread rỗng.
    sqlx::query("UPDATE memberships SET valid_to = NULL WHERE user_id=$1")
        .bind(w.a.id)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    w.answer(&w.c, q, "Câu trả lời thứ hai khi quyền đã khôi phục.")
        .await;
    drain(&w.e).await;
    assert_eq!(w.inbox(&w.a).await["items"].as_array().unwrap().len(), 1);
    sqlx::query("INSERT INTO user_sanctions(user_id, community_id, kind, reason, created_by) VALUES ($1,$2,'suspend','x',$3)").bind(w.a.id).bind(w.x).bind(w.ad.id).execute(&w.e.seeder).await.unwrap();
    // Suspend ⇒ có thể bị chặn đăng nhập/đọc; endpoint thông báo vẫn trả rỗng, không lộ tiêu đề.
    let (st, v) = call(&w.e.app, "GET", "/api/notifications", Some(&w.a), None).await;
    if st == StatusCode::OK {
        assert_eq!(v["items"].as_array().unwrap().len(), 0);
        assert_eq!(v["unread_count"], 0);
    }
    sqlx::query("UPDATE user_sanctions SET revoked_at = now()")
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(w.inbox(&w.a).await["items"].as_array().unwrap().len(), 1);
    // Câu hỏi bị ẩn ⇒ thông báo tương ứng biến mất khỏi danh sách (không lộ tiêu đề).
    sqlx::query("UPDATE questions SET status='hidden' WHERE id=$1")
        .bind(q)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    let v = w.inbox(&w.a).await;
    assert_eq!(
        (
            v["items"].as_array().unwrap().len(),
            v["unread_count"].as_i64()
        ),
        (0, Some(0))
    );
    // Membership hết hạn lúc đọc.
    sqlx::query("UPDATE questions SET status='open' WHERE id=$1")
        .bind(q)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    sqlx::query("UPDATE memberships SET valid_to = now() - interval '1 minute' WHERE user_id=$1")
        .bind(w.a.id)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    let (st, v) = call(&w.e.app, "GET", "/api/notifications", Some(&w.a), None).await;
    if st == StatusCode::OK {
        assert_eq!(v["items"].as_array().unwrap().len(), 0);
    }
}

#[tokio::test]
async fn isolation_between_users_and_rls_on_notifications() {
    let Some(w) = world().await else { return };
    let q = w.ask(&w.a, "Câu hỏi để thử cô lập thông báo").await;
    w.answer(&w.b, q, "Một câu trả lời để tạo thông báo.").await;
    drain(&w.e).await;
    let nid = w.inbox(&w.a).await["items"][0]["id"].as_i64().unwrap();
    // c không đánh dấu/đọc được thông báo của a: 404, và dòng không đổi.
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &format!("/api/notifications/{nid}/read"),
            Some(&w.c),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &format!("/api/notifications/{nid}/read"),
            Some(&w.out),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            "/api/notifications/read-all",
            Some(&w.c),
            None
        )
        .await
        .1["updated"],
        0
    );
    let unread: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM notifications WHERE user_id=$1 AND read_at IS NULL",
    )
    .bind(w.a.id)
    .fetch_one(&w.e.seeder)
    .await
    .unwrap();
    assert_eq!(unread, 1);
    // RLS (lớp 2): kể cả truy vấn thẳng bằng role app, người khác thấy 0 dòng.
    let mut tx = w.e.db.begin_as(w.c.id).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM notifications")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 0, "RLS own_rows");
    let ins = sqlx::query("INSERT INTO notifications(user_id, community_id, type, object_kind, object_id) VALUES ($1,$2,'x','question',$3)")
        .bind(w.a.id).bind(w.x).bind(q).execute(&mut *tx).await;
    assert!(ins.is_err(), "không được ghi thông báo cho người khác");
    drop(tx);
    let mut tx = w.e.db.begin_as(w.a.id).await.unwrap();
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM notifications")
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    assert_eq!(n, 1);
    let _ = w.y;
}

#[tokio::test]
async fn worker_replay_and_concurrency_do_not_duplicate() {
    let Some(w) = world().await else { return };
    let q = w.ask(&w.a, "Câu hỏi để thử worker chạy lại").await;
    for i in 0..3 {
        w.answer(&w.b, q, &format!("Câu trả lời số {i} cho câu hỏi."))
            .await;
    }
    w.comment(&w.c, q, &format!("Nhờ {} xem.", mention("B", &w.b)))
        .await;
    drain(&w.e).await;
    let snap = |w: &W| {
        let pool = w.e.seeder.clone();
        async move {
            sqlx::query_as::<_, (Uuid, String, i32, Option<i64>)>("SELECT user_id, type, count, event_id FROM notifications ORDER BY user_id, type, id").fetch_all(&pool).await.unwrap()
        }
    };
    let before = snap(&w).await;
    assert!(!before.is_empty());
    // Mô phỏng worker chết sau khi ghi thông báo nhưng trước khi đánh dấu outbox: xử lý lại TOÀN BỘ sự kiện.
    sqlx::query("UPDATE outbox SET processed_at = NULL, attempts = 0")
        .execute(&w.e.seeder)
        .await
        .unwrap();
    drain(&w.e).await;
    assert_eq!(
        snap(&w).await,
        before,
        "chạy lại không đổi, không nhân đôi, không đếm đôi"
    );
    // Hai worker đồng thời (khóa advisory ⇒ một bên nhường) và sự kiện mới: vẫn không trùng.
    w.answer(&w.c, q, "Câu trả lời mới trong lúc hai worker chạy.")
        .await;
    let (r1, r2) = tokio::join!(
        services::notify::process_batch(&w.e.worker, 100),
        services::notify::process_batch(&w.e.worker, 100)
    );
    r1.unwrap();
    r2.unwrap();
    drain(&w.e).await;
    let dup: i64 = sqlx::query_scalar("SELECT count(*) FROM (SELECT event_id, user_id FROM notifications GROUP BY 1,2 HAVING count(*) > 1) d").fetch_one(&w.e.seeder).await.unwrap();
    assert_eq!(dup, 0);
    let a_count: i32 =
        sqlx::query_scalar("SELECT count FROM notifications WHERE user_id=$1 AND type='answer'")
            .bind(w.a.id)
            .fetch_one(&w.e.seeder)
            .await
            .unwrap();
    assert_eq!(a_count, 4, "4 câu trả lời ⇒ đúng 4 (không 5, không 8)");
}

#[tokio::test]
async fn forum_replies_and_member_suggestions() {
    let Some(w) = world().await else { return };
    let (_, cat) = call(
        &w.e.app,
        "POST",
        &format!("/api/communities/{}/categories", w.x),
        Some(&w.ad),
        Some(json!({"slug": "chung", "name": "Chung"})),
    )
    .await;
    let (st, tp) = call(&w.e.app, "POST", &format!("/api/categories/{}/topics", uid(&cat)), Some(&w.a), Some(json!({"title": "Thảo luận về đánh giá rủi ro", "body_md": "Chúng ta nên ưu tiên tài sản nào?"}))).await;
    assert_eq!(st, StatusCode::CREATED, "{tp}");
    let t = uid(&tp);
    let (_, p2) = call(
        &w.e.app,
        "POST",
        &format!("/api/topics/{t}/posts"),
        Some(&w.b),
        Some(json!({"body_md": "Tôi nghĩ nên bắt đầu từ dữ liệu khách hàng."})),
    )
    .await;
    assert_eq!(p2["post_number"], 2);
    // c trả lời đích danh bài #2 và nhắc a.
    let (st, _) = call(&w.e.app, "POST", &format!("/api/topics/{t}/posts"), Some(&w.c), Some(json!({"body_md": format!("Đồng ý với bạn, {} nghĩ sao?", mention("An", &w.a)), "reply_to_post_number": 2}))).await;
    assert_eq!(st, StatusCode::CREATED);
    drain(&w.e).await;
    assert_eq!(w.types(&w.b).await, vec!["post_reply"]);
    let a_types = w.types(&w.a).await;
    assert!(a_types.contains(&"mention".to_string()), "{a_types:?}");
    assert_eq!(w.inbox(&w.b).await["items"][0]["object_kind"], "topic");
    // Chủ đề đóng/ẩn ⇒ thông báo biến khỏi danh sách.
    sqlx::query("UPDATE topics SET status='removed' WHERE id=$1")
        .bind(t)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(w.inbox(&w.b).await["items"].as_array().unwrap().len(), 0);

    // Gợi ý mention: tiền tố đầu từ, không dấu, chỉ thành viên community này, không lộ người ngoài.
    let (st, r) = call(
        &w.e.app,
        "GET",
        &format!("/api/communities/{}/members/suggest?q=tran", w.x),
        Some(&w.a),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(r.as_array().unwrap().len(), 1);
    assert_eq!(r[0]["display_name"], "Trần Thị Bình");
    assert_eq!(r[0]["id"], w.b.id.to_string());
    assert!(r[0].get("lms_user_id").is_none() && r[0].get("role").is_none());
    let (_, r) = call(
        &w.e.app,
        "GET",
        &format!("/api/communities/{}/members/suggest?q=binh", w.x),
        Some(&w.a),
        None,
    )
    .await;
    assert_eq!(r.as_array().unwrap().len(), 1, "khớp đầu một từ bất kỳ");
    let (_, r) = call(
        &w.e.app,
        "GET",
        &format!("/api/communities/{}/members/suggest?q=ou", w.x),
        Some(&w.a),
        None,
    )
    .await;
    assert_eq!(r.as_array().unwrap().len(), 0, "'Out' ở community khác");
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            &format!("/api/communities/{}/members/suggest?q=an", w.x),
            Some(&w.out),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            &format!("/api/communities/{}/members/suggest?q=a", w.x),
            Some(&w.a),
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (st, r) = call(
        &w.e.app,
        "GET",
        &format!("/api/communities/{}/members/suggest?q=%25%25", w.x),
        Some(&w.a),
        None,
    )
    .await;
    assert_eq!(
        (st, r.as_array().unwrap().len()),
        (StatusCode::OK, 0),
        "ký tự LIKE được escape"
    );
}
