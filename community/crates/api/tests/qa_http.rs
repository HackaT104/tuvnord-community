#![allow(clippy::unwrap_used, clippy::expect_used)]
//! S0: policy + RLS + sanitize + idempotency + rate limit + outbox qua HTTP, DB thật.
mod common;
use axum::http::{StatusCode, header};
use common::*;
use community_api::Limits;
use uuid::Uuid;

#[tokio::test]
async fn cross_community_isolation_over_http() {
    let Some(e) = setup().await else {
        eprintln!("SKIPPED qa http tests: env not set");
        return;
    };
    let (x, y) = (
        community(&e.seeder, "x").await,
        community(&e.seeder, "y").await,
    );
    let a = person(&e, "A", &[(x, "member", "full")]).await;
    let b = person(&e, "B", &[(y, "member", "full")]).await;
    let c = person(&e, "C", &[(x, "member", "readonly")]).await;
    let m = person(&e, "M", &[(x, "moderator", "full")]).await;

    let (st, _, body) = ask(
        &e.app,
        &a,
        x,
        "Kiểm toán nội bộ là gì?",
        "Nội dung **câu hỏi**",
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{body}");
    let qid = id_of(&body);
    assert_eq!(
        send(
            &e.app,
            get(&format!("/api/questions/{qid}"), Some(&a.cookie))
        )
        .await
        .0,
        StatusCode::OK
    );
    // Thành viên khác của cùng community đọc được; readonly đọc được.
    assert_eq!(
        send(
            &e.app,
            get(&format!("/api/questions/{qid}"), Some(&c.cookie))
        )
        .await
        .0,
        StatusCode::OK
    );
    // Người ở community khác: 404 (không lộ sự tồn tại), cả đọc lẫn ghi.
    assert_eq!(
        send(
            &e.app,
            get(&format!("/api/questions/{qid}"), Some(&b.cookie))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        ask(&e.app, &b, x, "Chèn trái phép vào X", "x", None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    // Id không tồn tại cho cùng mã 404 như id tồn tại nhưng bị che.
    assert_eq!(
        send(
            &e.app,
            get(
                &format!("/api/questions/{}", Uuid::now_v7()),
                Some(&b.cookie)
            )
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    // Chưa đăng nhập.
    assert_eq!(
        send(&e.app, get(&format!("/api/questions/{qid}"), None))
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    // Readonly: đọc được nhưng không ghi (403, vì đã thấy community).
    assert_eq!(
        ask(&e.app, &c, x, "Readonly cố gắng hỏi", "x", None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    // Community không tồn tại: 404.
    assert_eq!(
        ask(
            &e.app,
            &a,
            Uuid::now_v7(),
            "Community không tồn tại",
            "x",
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    // Không có câu hỏi nào bị tạo ngoài ý muốn.
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM questions")
        .fetch_one(&e.seeder)
        .await
        .unwrap();
    assert_eq!(n, 1);

    // Câu hỏi hidden: chỉ tác giả và staff thấy.
    sqlx::query("UPDATE questions SET status='hidden' WHERE id=$1")
        .bind(qid)
        .execute(&e.seeder)
        .await
        .unwrap();
    assert_eq!(
        send(
            &e.app,
            get(&format!("/api/questions/{qid}"), Some(&a.cookie))
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        send(
            &e.app,
            get(&format!("/api/questions/{qid}"), Some(&m.cookie))
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        send(
            &e.app,
            get(&format!("/api/questions/{qid}"), Some(&c.cookie))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    // Mất membership ⇒ mất quyền ngay request kế tiếp.
    sqlx::query("UPDATE questions SET status='open' WHERE id=$1")
        .bind(qid)
        .execute(&e.seeder)
        .await
        .unwrap();
    sqlx::query("DELETE FROM memberships WHERE user_id=$1")
        .bind(c.id)
        .execute(&e.seeder)
        .await
        .unwrap();
    assert_eq!(
        send(
            &e.app,
            get(&format!("/api/questions/{qid}"), Some(&c.cookie))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    // valid_to đã qua ⇒ coi như không còn là thành viên.
    sqlx::query("UPDATE memberships SET valid_to = now() - interval '1 second' WHERE user_id=$1")
        .bind(a.id)
        .execute(&e.seeder)
        .await
        .unwrap();
    assert_eq!(
        send(
            &e.app,
            get(&format!("/api/questions/{qid}"), Some(&a.cookie))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn sanctions_and_csrf_and_validation() {
    let Some(e) = setup().await else { return };
    let x = community(&e.seeder, "x").await;
    let d = person(&e, "D", &[(x, "member", "full")]).await;
    sqlx::query("INSERT INTO user_sanctions(user_id,community_id,kind,reason,created_by) VALUES ($1,$2,'silence','test',$1)")
        .bind(d.id)
        .bind(x)
        .execute(&e.seeder)
        .await
        .unwrap();
    assert_eq!(
        ask(&e.app, &d, x, "Bị silence không được hỏi", "x", None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    sqlx::query("UPDATE user_sanctions SET expires_at = now() - interval '1 second'")
        .execute(&e.seeder)
        .await
        .unwrap();
    assert_eq!(
        ask(&e.app, &d, x, "Silence đã hết hạn thì hỏi được", "x", None)
            .await
            .0,
        StatusCode::CREATED
    );
    sqlx::query("INSERT INTO user_sanctions(user_id,community_id,kind,reason,created_by) VALUES ($1,NULL,'suspend','test',$1)")
        .bind(d.id)
        .execute(&e.seeder)
        .await
        .unwrap();
    assert_eq!(
        ask(&e.app, &d, x, "Suspend toàn hệ thống", "x", None)
            .await
            .0,
        StatusCode::NOT_FOUND,
        "suspended không thấy gì"
    );
    sqlx::query("UPDATE user_sanctions SET revoked_at = now() WHERE kind='suspend'")
        .execute(&e.seeder)
        .await
        .unwrap();
    // CSRF: thiếu/sai Origin.
    let uri = format!("/api/communities/{x}/questions");
    let body = serde_json::json!({"title": "Tiêu đề hợp lệ", "body_md": "x"});
    assert_eq!(
        send(
            &e.app,
            post(&uri, Some(&d.cookie), None, body.clone(), None)
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(
            &e.app,
            post(&uri, Some(&d.cookie), None, body, Some("https://evil.test"))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    // Validation.
    assert_eq!(
        ask(&e.app, &d, x, "ngắn", "x", None).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        ask(&e.app, &d, x, "Tiêu đề hợp lệ", "   ", None).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        ask(&e.app, &d, x, &"a".repeat(151), "x", None).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        ask(&e.app, &d, x, "Idempotency ngắn", "x", Some("short"))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        send(&e.app, get("/api/questions/not-a-uuid", Some(&d.cookie)))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
}

#[tokio::test]
async fn xss_payloads_never_reach_stored_html() {
    let Some(e) = setup().await else { return };
    let x = community(&e.seeder, "x").await;
    let a = person(&e, "A", &[(x, "member", "full")]).await;
    let payloads = [
        "<script>alert(1)</script>",
        "<img src=x onerror=alert(1)>",
        "[click](javascript:alert(1))",
        "<svg onload=alert(1)>",
        "<iframe src=\"https://evil.test\"></iframe>",
    ];
    for (i, p) in payloads.iter().enumerate() {
        // Tiêu đề chứa HTML cũng được lưu nguyên dạng văn bản; client hiển thị bằng text node (không innerHTML).
        let (st, _, body) = ask(&e.app, &a, x, &format!("Câu hỏi thử số {i}"), p, None).await;
        assert_eq!(st, StatusCode::CREATED, "{body}");
        let html: String = sqlx::query_scalar("SELECT body_html FROM questions WHERE id=$1")
            .bind(id_of(&body))
            .fetch_one(&e.seeder)
            .await
            .unwrap();
        let lower = html.to_lowercase();
        for bad in ["<script", "<img", "<svg", "<iframe", "href=\"javascript"] {
            assert!(!lower.contains(bad), "payload {p:?} → {html:?}");
        }
        let (_, _, got) = send(
            &e.app,
            get(&format!("/api/questions/{}", id_of(&body)), Some(&a.cookie)),
        )
        .await;
        assert!(!got.to_lowercase().contains("<script"), "{got}");
    }
}

#[tokio::test]
async fn idempotency_key_semantics_and_concurrency() {
    let limits = Limits {
        create_content: (1000, 3600),
        login_ip: (1000, 60),
        write: (1_000_000, 60),
        ..Limits::default()
    };
    let Some(e) = setup_with(limits).await else {
        return;
    };
    let x = community(&e.seeder, "x").await;
    let a = person(&e, "A", &[(x, "member", "full")]).await;
    let (s1, _, b1) = ask(
        &e.app,
        &a,
        x,
        "Tiêu đề idempotent",
        "nội dung",
        Some("key-aaaaaaaa"),
    )
    .await;
    assert_eq!(s1, StatusCode::CREATED);
    let (s2, h2, b2) = ask(
        &e.app,
        &a,
        x,
        "Tiêu đề idempotent",
        "nội dung",
        Some("key-aaaaaaaa"),
    )
    .await;
    assert_eq!(s2, StatusCode::OK);
    assert_eq!(h2.get("idempotent-replayed").unwrap(), "true");
    assert_eq!(id_of(&b1), id_of(&b2));
    // Cùng key, nội dung khác ⇒ 422.
    assert_eq!(
        ask(
            &e.app,
            &a,
            x,
            "Tiêu đề idempotent",
            "nội dung KHÁC",
            Some("key-aaaaaaaa")
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    // Cùng key nhưng người khác ⇒ không đụng nhau.
    let b = person(&e, "B", &[(x, "member", "full")]).await;
    assert_eq!(
        ask(
            &e.app,
            &b,
            x,
            "Tiêu đề idempotent",
            "nội dung",
            Some("key-aaaaaaaa")
        )
        .await
        .0,
        StatusCode::CREATED
    );
    // 12 request đồng thời cùng key ⇒ đúng 1 bản ghi.
    let mut hs = vec![];
    for _ in 0..12 {
        let (app, cookie) = (e.app.clone(), a.cookie.clone());
        hs.push(tokio::spawn(async move {
            let p = Person {
                cookie,
                id: Uuid::nil(),
            };
            ask(
                &app,
                &p,
                x,
                "Đua nhau tạo câu hỏi",
                "nội dung đua",
                Some("race-key-0001"),
            )
            .await
        }));
    }
    let mut ids = std::collections::HashSet::new();
    let mut created = 0;
    for h in hs {
        let (st, _, body) = h.await.unwrap();
        assert!(
            st == StatusCode::CREATED || st == StatusCode::OK,
            "{st} {body}"
        );
        if st == StatusCode::CREATED {
            created += 1;
        }
        ids.insert(id_of(&body));
    }
    assert_eq!((created, ids.len()), (1, 1));
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM questions WHERE title='Đua nhau tạo câu hỏi'")
            .fetch_one(&e.seeder)
            .await
            .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn outbox_event_only_for_real_creations() {
    let Some(e) = setup().await else { return };
    let x = community(&e.seeder, "x").await;
    let a = person(&e, "A", &[(x, "member", "full")]).await;
    ask(&e.app, &a, x, "Tạo một câu hỏi", "n", Some("key-outbox-1")).await;
    ask(&e.app, &a, x, "Tạo một câu hỏi", "n", Some("key-outbox-1")).await; // replay
    ask(&e.app, &a, x, "ngắn", "n", None).await; // invalid
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM outbox WHERE event_type='question.created'")
            .fetch_one(&e.seeder)
            .await
            .unwrap();
    assert_eq!(n, 1);
}

#[tokio::test]
async fn rate_limits_apply_per_user_and_per_ip() {
    let Some(e) = setup_with(Limits {
        create_content: (3, 3600),
        login_ip: (2, 60),
        write: (1_000_000, 60),
        ..Limits::default()
    })
    .await
    else {
        return;
    };
    // login_ip=2: 2 lần /auth/login đầu OK, lần thứ 3 bị 429 (person() dùng /auth/login nên tự đếm).
    assert!(
        send(&e.app, get("/auth/login", None))
            .await
            .0
            .is_redirection()
    );
    assert!(
        send(&e.app, get("/auth/login", None))
            .await
            .0
            .is_redirection()
    );
    let (st, h, _) = send(&e.app, get("/auth/login", None)).await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS);
    assert!(h.contains_key(header::RETRY_AFTER));
}

#[tokio::test]
async fn create_content_rate_limit_is_per_user() {
    let Some(e) = setup_with(Limits {
        create_content: (3, 3600),
        login_ip: (1000, 60),
        write: (1_000_000, 60),
        ..Limits::default()
    })
    .await
    else {
        return;
    };
    let x = community(&e.seeder, "x").await;
    let a = person(&e, "A", &[(x, "member", "full")]).await;
    let b = person(&e, "B", &[(x, "member", "full")]).await;
    for i in 0..3 {
        assert_eq!(
            ask(&e.app, &a, x, &format!("Câu hỏi hợp lệ số {i}"), "n", None)
                .await
                .0,
            StatusCode::CREATED
        );
    }
    let (st, h, _) = ask(&e.app, &a, x, "Câu hỏi thứ tư bị chặn", "n", None).await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS);
    assert!(h.contains_key(header::RETRY_AFTER));
    assert_eq!(
        ask(&e.app, &b, x, "Người khác vẫn hỏi được", "n", None)
            .await
            .0,
        StatusCode::CREATED
    );
}
