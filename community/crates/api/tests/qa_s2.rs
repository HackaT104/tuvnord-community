#![allow(clippy::unwrap_used, clippy::expect_used)]
//! S2: Q&A lõi qua HTTP + DB thật (danh sách phân trang, sửa/xóa mềm, revision, trả lời, bình luận, modlog).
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

fn limits() -> Limits {
    Limits {
        create_content: (10_000, 3600),
        login_ip: (10_000, 60),
        write: (1_000_000, 60),
        ..Limits::default()
    }
}

async fn call(
    app: &Router,
    method: &str,
    uri: &str,
    p: Option<&Person>,
    body: Option<Value>,
    idem: Option<&str>,
) -> (StatusCode, Value) {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header("origin", ORIGIN);
    if let Some(p) = p {
        b = b.header(header::COOKIE, &p.cookie);
    }
    if let Some(k) = idem {
        b = b.header("idempotency-key", k);
    }
    let req = if let Some(v) = body {
        b.header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(v.to_string()))
            .unwrap()
    } else {
        b.body(Body::empty()).unwrap()
    };
    let (st, _, text) = send(app, req).await;
    (st, serde_json::from_str(&text).unwrap_or(Value::Null))
}

fn uid(v: &Value) -> Uuid {
    v["id"].as_str().unwrap().parse().unwrap()
}

async fn new_q(e: &Env, p: &Person, c: Uuid, title: &str) -> Uuid {
    let (st, v) = call(
        &e.app,
        "POST",
        &format!("/api/communities/{c}/questions"),
        Some(p),
        Some(json!({"title": title, "body_md": "nội dung câu hỏi"})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    uid(&v)
}

async fn new_a(e: &Env, p: &Person, q: Uuid, body: &str) -> Uuid {
    let (st, v) = call(
        &e.app,
        "POST",
        &format!("/api/questions/{q}/answers"),
        Some(p),
        Some(json!({"body_md": body})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    uid(&v)
}

async fn count(e: &Env, sql: &str) -> i64 {
    sqlx::query_scalar(sql).fetch_one(&e.seeder).await.unwrap()
}

struct World {
    e: Env,
    x: Uuid,
    y: Uuid,
    a: Person,
    b: Person,
    m: Person,
    ro: Person,
    out: Person,
}

async fn world() -> Option<World> {
    let e = setup_with(limits()).await?;
    let (x, y) = (
        community(&e.seeder, "x").await,
        community(&e.seeder, "y").await,
    );
    let a = person(&e, "An", &[(x, "member", "full")]).await;
    let b = person(&e, "Bình", &[(x, "member", "full")]).await;
    let m = person(&e, "Mod", &[(x, "moderator", "full")]).await;
    let ro = person(&e, "ReadOnly", &[(x, "member", "readonly")]).await;
    let out = person(&e, "Out", &[(y, "member", "full")]).await;
    Some(World {
        e,
        x,
        y,
        a,
        b,
        m,
        ro,
        out,
    })
}

#[tokio::test]
async fn list_pagination_ordering_and_visibility() {
    let Some(w) = world().await else {
        eprintln!("SKIPPED s2 tests: env not set");
        return;
    };
    let mut ids = vec![];
    for i in 0..5 {
        ids.push(new_q(&w.e, &w.a, w.x, &format!("Câu hỏi số {i} về kiểm toán")).await);
    }
    let base = format!("/api/communities/{}/questions", w.x);
    // Phân trang 2/2/1, không trùng, mới nhất trước.
    let mut seen = vec![];
    let mut cursor: Option<String> = None;
    let mut pages = 0;
    loop {
        let uri = match &cursor {
            Some(c) => format!("{base}?limit=2&cursor={c}"),
            None => format!("{base}?limit=2"),
        };
        let (st, v) = call(&w.e.app, "GET", &uri, Some(&w.b), None, None).await;
        assert_eq!(st, StatusCode::OK, "{v}");
        pages += 1;
        for it in v["items"].as_array().unwrap() {
            seen.push(uid(it));
        }
        match v["next_cursor"].as_str() {
            Some(c) => cursor = Some(c.to_string()),
            None => break,
        }
    }
    assert_eq!(pages, 3);
    let mut expect = ids.clone();
    expect.reverse();
    assert_eq!(seen, expect, "mới nhất trước, đủ 5, không trùng");
    // Trả lời câu hỏi cũ nhất ⇒ lên đầu (last_activity_at).
    new_a(&w.e, &w.b, ids[0], "trả lời làm câu hỏi cũ nổi lên").await;
    let (_, v) = call(
        &w.e.app,
        "GET",
        &format!("{base}?limit=1"),
        Some(&w.b),
        None,
        None,
    )
    .await;
    assert_eq!(uid(&v["items"][0]), ids[0]);
    assert_eq!(v["items"][0]["answer_count"], 1);
    // Xóa/ẩn/pending không xuất hiện trong danh sách.
    sqlx::query("UPDATE questions SET status='hidden' WHERE id=$1")
        .bind(ids[1])
        .execute(&w.e.seeder)
        .await
        .unwrap();
    sqlx::query("UPDATE questions SET status='pending' WHERE id=$1")
        .bind(ids[2])
        .execute(&w.e.seeder)
        .await
        .unwrap();
    sqlx::query("UPDATE questions SET status='deleted' WHERE id=$1")
        .bind(ids[3])
        .execute(&w.e.seeder)
        .await
        .unwrap();
    let (_, v) = call(&w.e.app, "GET", &base, Some(&w.b), None, None).await;
    let got: Vec<Uuid> = v["items"].as_array().unwrap().iter().map(uid).collect();
    assert_eq!(got.len(), 2);
    assert!(got.contains(&ids[0]) && got.contains(&ids[4]));
    // Cô lập + đầu vào xấu.
    assert_eq!(
        call(&w.e.app, "GET", &base, Some(&w.out), None, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&w.e.app, "GET", &base, None, None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            &format!("{base}?cursor=@@@"),
            Some(&w.b),
            None,
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let forged = base64_cursor("2020-01-01'; DROP TABLE questions;--", Uuid::nil());
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            &format!("{base}?cursor={forged}"),
            Some(&w.b),
            None,
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            &format!("{base}?limit=100000"),
            Some(&w.b),
            None,
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(count(&w.e, "SELECT count(*) FROM questions").await, 5);
}

fn base64_cursor(ts: &str, id: Uuid) -> String {
    use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
    URL_SAFE_NO_PAD.encode(format!("{ts}|{id}"))
}

#[tokio::test]
async fn question_edit_revisions_and_permissions() {
    let Some(w) = world().await else { return };
    let q = new_q(&w.e, &w.a, w.x, "Tiêu đề gốc của câu hỏi").await;
    let uri = format!("/api/questions/{q}");
    // Tác giả sửa.
    let (st, v) = call(
        &w.e.app,
        "PATCH",
        &uri,
        Some(&w.a),
        Some(json!({"title": "Tiêu đề đã sửa", "body_md": "**nội dung mới**"})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert!(
        v["body_html"]
            .as_str()
            .unwrap()
            .contains("<strong>nội dung mới</strong>")
    );
    // Không đổi gì ⇒ không tạo revision; không có trường nào ⇒ 422.
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &uri,
            Some(&w.a),
            Some(json!({"title": "Tiêu đề đã sửa"})),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(&w.e.app, "PATCH", &uri, Some(&w.a), Some(json!({})), None)
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &uri,
            Some(&w.a),
            Some(json!({"title": "ngắn"})),
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    // Người khác cùng community: 403; readonly: 403; ngoài: 404; chưa đăng nhập: 401.
    for (p, want) in [
        (&w.b, StatusCode::FORBIDDEN),
        (&w.ro, StatusCode::FORBIDDEN),
        (&w.out, StatusCode::NOT_FOUND),
    ] {
        assert_eq!(
            call(
                &w.e.app,
                "PATCH",
                &uri,
                Some(p),
                Some(json!({"title": "Kẻ lạ sửa tiêu đề"})),
                None
            )
            .await
            .0,
            want
        );
    }
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &uri,
            None,
            Some(json!({"title": "Ẩn danh sửa tiêu đề"})),
            None
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    // Moderator sửa được; revision ghi đúng người sửa.
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &uri,
            Some(&w.m),
            Some(json!({"body_md": "<script>alert(1)</script> mod chỉnh"})),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    let (_, v) = call(&w.e.app, "GET", &uri, Some(&w.b), None, None).await;
    assert!(!v["body_html"].as_str().unwrap().contains("<script"), "{v}");
    let (st, revs) = call(
        &w.e.app,
        "GET",
        &format!("{uri}/revisions"),
        Some(&w.b),
        None,
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    let revs = revs.as_array().unwrap();
    assert_eq!(revs.len(), 3, "gốc + sửa của tác giả + sửa của mod");
    assert_eq!(revs[0]["title"], "Tiêu đề gốc của câu hỏi");
    assert_eq!(revs[1]["editor_name"], "An");
    assert_eq!(revs[2]["editor_name"], "Mod");
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            &format!("{uri}/revisions"),
            Some(&w.out),
            None,
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    // Câu hỏi đóng: tác giả không sửa được.
    sqlx::query("UPDATE questions SET status='closed', close_reason='resolved' WHERE id=$1")
        .bind(q)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &uri,
            Some(&w.a),
            Some(json!({"title": "Sửa khi đã đóng câu hỏi"})),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn question_delete_rules_and_modlog() {
    let Some(w) = world().await else { return };
    // Tác giả xóa câu hỏi chưa có trả lời ⇒ 204; sau đó 404 với người thường và tác giả.
    let q1 = new_q(&w.e, &w.a, w.x, "Câu hỏi sẽ bị tác giả xóa").await;
    assert_eq!(
        call(
            &w.e.app,
            "DELETE",
            &format!("/api/questions/{q1}"),
            Some(&w.a),
            None,
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            &format!("/api/questions/{q1}"),
            Some(&w.b),
            None,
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
            &format!("/api/questions/{q1}"),
            Some(&w.m),
            None,
            None
        )
        .await
        .0,
        StatusCode::OK,
        "staff vẫn thấy"
    );
    assert_eq!(
        count(&w.e, "SELECT count(*) FROM modlog").await,
        0,
        "tác giả tự xóa không ghi modlog"
    );
    // Có trả lời ⇒ tác giả không được xóa (403); người khác 403.
    let q2 = new_q(&w.e, &w.a, w.x, "Câu hỏi đã có trả lời rồi").await;
    new_a(&w.e, &w.b, q2, "đây là một trả lời").await;
    let uri = format!("/api/questions/{q2}");
    assert_eq!(
        call(&w.e.app, "DELETE", &uri, Some(&w.a), None, None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&w.e.app, "DELETE", &uri, Some(&w.b), None, None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&w.e.app, "DELETE", &uri, Some(&w.out), None, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    // Staff: cần lý do.
    assert_eq!(
        call(&w.e.app, "DELETE", &uri, Some(&w.m), None, None)
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(
            &w.e.app,
            "DELETE",
            &uri,
            Some(&w.m),
            Some(json!({"reason": "x"})),
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        count(
            &w.e,
            "SELECT count(*) FROM questions WHERE status='deleted'"
        )
        .await,
        1
    );
    assert_eq!(
        call(
            &w.e.app,
            "DELETE",
            &uri,
            Some(&w.m),
            Some(json!({"reason": "Nội dung vi phạm quy định"})),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(
            &w.e.app,
            "DELETE",
            &uri,
            Some(&w.m),
            Some(json!({"reason": "Nội dung vi phạm quy định"})),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT,
        "idempotent"
    );
    let (n, reason): (i64, String) = sqlx::query_as(
        "SELECT count(*), max(reason) FROM modlog WHERE target_kind='question' AND kind='remove'",
    )
    .fetch_one(&w.e.seeder)
    .await
    .unwrap();
    assert_eq!(
        (n, reason.as_str()),
        (1, "Nội dung vi phạm quy định"),
        "đúng 1 dòng modlog"
    );
    assert_eq!(
        call(&w.e.app, "GET", &uri, Some(&w.b), None, None).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn answers_lifecycle_counts_and_permissions() {
    let Some(w) = world().await else { return };
    let q = new_q(&w.e, &w.a, w.x, "Câu hỏi để thử trả lời").await;
    let ans = format!("/api/questions/{q}/answers");
    let a1 = new_a(&w.e, &w.b, q, "trả lời đầu tiên của Bình").await;
    // Tác giả câu hỏi cũng trả lời được.
    new_a(&w.e, &w.a, q, "tác giả tự trả lời thêm").await;
    // Cấm: readonly (403), ngoài (404), chưa đăng nhập (401), nội dung ngắn (422).
    let body = Some(json!({"body_md": "một trả lời hợp lệ"}));
    assert_eq!(
        call(&w.e.app, "POST", &ans, Some(&w.ro), body.clone(), None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&w.e.app, "POST", &ans, Some(&w.out), body.clone(), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&w.e.app, "POST", &ans, None, body.clone(), None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &ans,
            Some(&w.b),
            Some(json!({"body_md": "ngắn"})),
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    // Idempotency: phát lại không tăng đếm.
    let (s1, v1) = call(
        &w.e.app,
        "POST",
        &ans,
        Some(&w.b),
        body.clone(),
        Some("ans-key-0001"),
    )
    .await;
    let (s2, v2) = call(
        &w.e.app,
        "POST",
        &ans,
        Some(&w.b),
        body.clone(),
        Some("ans-key-0001"),
    )
    .await;
    assert_eq!((s1, s2), (StatusCode::CREATED, StatusCode::OK));
    assert_eq!(uid(&v1), uid(&v2));
    assert_eq!(
        count(
            &w.e,
            &format!("SELECT answer_count::bigint FROM questions WHERE id='{q}'")
        )
        .await,
        3
    );
    // Liệt kê: 3 câu trả lời; hidden chỉ tác giả và staff thấy.
    let (_, v) = call(&w.e.app, "GET", &ans, Some(&w.b), None, None).await;
    assert_eq!(v.as_array().unwrap().len(), 3);
    sqlx::query("UPDATE answers SET status='hidden' WHERE id=$1")
        .bind(a1)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    let n_for = |p: &Person| {
        let (app, uri, p) = (
            w.e.app.clone(),
            ans.clone(),
            Person {
                cookie: p.cookie.clone(),
                id: p.id,
            },
        );
        async move {
            call(&app, "GET", &uri, Some(&p), None, None)
                .await
                .1
                .as_array()
                .unwrap()
                .len()
        }
    };
    assert_eq!(
        n_for(&w.a).await,
        2,
        "người thường không thấy câu trả lời bị ẩn"
    );
    assert_eq!(n_for(&w.b).await, 3, "tác giả thấy");
    assert_eq!(n_for(&w.m).await, 3, "staff thấy");
    sqlx::query("UPDATE answers SET status='visible' WHERE id=$1")
        .bind(a1)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    // Sửa: tác giả OK + revision; người khác 403; mod OK.
    let au = format!("/api/answers/{a1}");
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &au,
            Some(&w.b),
            Some(json!({"body_md": "đã chỉnh sửa trả lời"})),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &au,
            Some(&w.a),
            Some(json!({"body_md": "kẻ khác chỉnh sửa trả lời"})),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &au,
            Some(&w.out),
            Some(json!({"body_md": "người ngoài chỉnh sửa"})),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (_, revs) = call(
        &w.e.app,
        "GET",
        &format!("{au}/revisions"),
        Some(&w.a),
        None,
        None,
    )
    .await;
    assert_eq!(revs.as_array().unwrap().len(), 2);
    // Xóa: tác giả ⇒ 204, đếm giảm; staff cần lý do + modlog.
    assert_eq!(
        call(&w.e.app, "DELETE", &au, Some(&w.b), None, None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        count(
            &w.e,
            &format!("SELECT answer_count::bigint FROM questions WHERE id='{q}'")
        )
        .await,
        2
    );
    assert_eq!(
        call(&w.e.app, "DELETE", &au, Some(&w.b), None, None)
            .await
            .0,
        StatusCode::NOT_FOUND,
        "đã xóa: tác giả không còn thấy"
    );
    let other = new_a(&w.e, &w.b, q, "một trả lời khác để mod xóa").await;
    assert_eq!(
        call(
            &w.e.app,
            "DELETE",
            &format!("/api/answers/{other}"),
            Some(&w.m),
            None,
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(
            &w.e.app,
            "DELETE",
            &format!("/api/answers/{other}"),
            Some(&w.m),
            Some(json!({"reason": "Trả lời sai lạc"})),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        count(
            &w.e,
            "SELECT count(*) FROM modlog WHERE target_kind='answer'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &w.e,
            &format!("SELECT answer_count::bigint FROM questions WHERE id='{q}'")
        )
        .await,
        2
    );
    // Câu hỏi đóng ⇒ không trả lời mới (403).
    sqlx::query("UPDATE questions SET status='closed', close_reason='resolved' WHERE id=$1")
        .bind(q)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(
        call(&w.e.app, "POST", &ans, Some(&w.b), body, None).await.0,
        StatusCode::FORBIDDEN
    );
    // XSS trong câu trả lời.
    let q2 = new_q(&w.e, &w.a, w.x, "Câu hỏi thử XSS trong trả lời").await;
    let xa = new_a(
        &w.e,
        &w.b,
        q2,
        "<img src=x onerror=alert(1)> [x](javascript:alert(1))",
    )
    .await;
    let html: String = sqlx::query_scalar("SELECT body_html FROM answers WHERE id=$1")
        .bind(xa)
        .fetch_one(&w.e.seeder)
        .await
        .unwrap();
    assert!(
        !html.to_lowercase().contains("<img") && !html.contains("href=\"javascript"),
        "{html}"
    );
    let _ = w.y;
}

#[tokio::test]
async fn concurrent_answers_keep_count_exact() {
    let Some(w) = world().await else { return };
    let q = new_q(&w.e, &w.a, w.x, "Câu hỏi nhiều người cùng trả lời").await;
    let mut people = vec![];
    for i in 0..10 {
        people.push(person(&w.e, &format!("U{i}"), &[(w.x, "member", "full")]).await);
    }
    let mut hs = vec![];
    for (i, p) in people.into_iter().enumerate() {
        let app = w.e.app.clone();
        hs.push(tokio::spawn(async move {
            call(
                &app,
                "POST",
                &format!("/api/questions/{q}/answers"),
                Some(&p),
                Some(json!({"body_md": format!("trả lời đồng thời số {i}")})),
                None,
            )
            .await
            .0
        }));
    }
    for h in hs {
        assert_eq!(h.await.unwrap(), StatusCode::CREATED);
    }
    assert_eq!(
        count(
            &w.e,
            &format!("SELECT answer_count::bigint FROM questions WHERE id='{q}'")
        )
        .await,
        10
    );
    assert_eq!(
        count(
            &w.e,
            &format!("SELECT count(*) FROM answers WHERE question_id='{q}'")
        )
        .await,
        10
    );
}

#[tokio::test]
async fn comments_plain_text_limits_and_permissions() {
    let Some(w) = world().await else { return };
    let q = new_q(&w.e, &w.a, w.x, "Câu hỏi để bình luận").await;
    let a = new_a(&w.e, &w.b, q, "một trả lời để bình luận").await;
    let cq = format!("/api/questions/{q}/comments");
    let ca = format!("/api/answers/{a}/comments");
    let (st, v) = call(
        &w.e.app,
        "POST",
        &cq,
        Some(&w.b),
        Some(json!({"body": "<b>đậm</b> & \"trích\""})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    assert_eq!(
        v["body"], "<b>đậm</b> & \"trích\"",
        "văn bản thuần lưu nguyên, client hiển thị bằng text node"
    );
    let c1 = uid(&v);
    let (st, _) = call(
        &w.e.app,
        "POST",
        &ca,
        Some(&w.a),
        Some(json!({"body": "bình luận cho trả lời"})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(
        call(&w.e.app, "GET", &cq, Some(&w.a), None, None)
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        call(&w.e.app, "GET", &ca, Some(&w.a), None, None)
            .await
            .1
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Giới hạn độ dài.
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &cq,
            Some(&w.b),
            Some(json!({"body": "a"})),
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &cq,
            Some(&w.b),
            Some(json!({"body": "a".repeat(601)})),
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &cq,
            Some(&w.b),
            Some(json!({"body": "ế".repeat(600)})),
            None
        )
        .await
        .0,
        StatusCode::CREATED,
        "600 ký tự (đếm theo ký tự, không theo byte)"
    );
    // Quyền.
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &cq,
            Some(&w.ro),
            Some(json!({"body": "readonly bình luận"})),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    for uri in [&cq, &ca] {
        assert_eq!(
            call(
                &w.e.app,
                "POST",
                uri,
                Some(&w.out),
                Some(json!({"body": "người ngoài bình luận"})),
                None
            )
            .await
            .0,
            StatusCode::NOT_FOUND
        );
        assert_eq!(
            call(&w.e.app, "GET", uri, Some(&w.out), None, None).await.0,
            StatusCode::NOT_FOUND
        );
    }
    // Idempotency.
    let k = Some("cmt-key-0001");
    let (s1, v1) = call(
        &w.e.app,
        "POST",
        &cq,
        Some(&w.b),
        Some(json!({"body": "bình luận idempotent"})),
        k,
    )
    .await;
    let (s2, v2) = call(
        &w.e.app,
        "POST",
        &cq,
        Some(&w.b),
        Some(json!({"body": "bình luận idempotent"})),
        k,
    )
    .await;
    assert_eq!(
        (s1, s2, uid(&v1)),
        (StatusCode::CREATED, StatusCode::OK, uid(&v2))
    );
    // Xóa: tác giả OK; người khác 403; staff cần lý do + modlog; xóa rồi member không thấy, staff thấy.
    let cu = format!("/api/comments/{c1}");
    assert_eq!(
        call(&w.e.app, "DELETE", &cu, Some(&w.a), None, None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&w.e.app, "DELETE", &cu, Some(&w.out), None, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&w.e.app, "DELETE", &cu, Some(&w.b), None, None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    let visible = |p: &Person| {
        let (app, uri, p) = (
            w.e.app.clone(),
            cq.clone(),
            Person {
                cookie: p.cookie.clone(),
                id: p.id,
            },
        );
        async move {
            call(&app, "GET", &uri, Some(&p), None, None)
                .await
                .1
                .as_array()
                .unwrap()
                .len()
        }
    };
    assert_eq!(visible(&w.a).await, 2);
    assert_eq!(visible(&w.m).await, 3);
    let (_, other) = call(
        &w.e.app,
        "POST",
        &cq,
        Some(&w.b),
        Some(json!({"body": "để mod xóa bình luận này"})),
        None,
    )
    .await;
    let ou = format!("/api/comments/{}", uid(&other));
    assert_eq!(
        call(&w.e.app, "DELETE", &ou, Some(&w.m), None, None)
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(
            &w.e.app,
            "DELETE",
            &ou,
            Some(&w.m),
            Some(json!({"reason": "Spam quảng cáo"})),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        count(
            &w.e,
            "SELECT count(*) FROM modlog WHERE target_kind='comment'"
        )
        .await,
        1
    );
    // Bình luận trên câu hỏi đóng ⇒ 403 (giới hạn hiện tại của policy).
    sqlx::query("UPDATE questions SET status='closed', close_reason='resolved' WHERE id=$1")
        .bind(q)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &cq,
            Some(&w.b),
            Some(json!({"body": "bình luận khi đã đóng"})),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn outbox_events_for_answers_and_comments_only_on_real_creation() {
    let Some(w) = world().await else { return };
    let q = new_q(&w.e, &w.a, w.x, "Câu hỏi kiểm tra outbox").await;
    let a = format!("/api/questions/{q}/answers");
    call(
        &w.e.app,
        "POST",
        &a,
        Some(&w.b),
        Some(json!({"body_md": "trả lời có outbox"})),
        Some("ob-key-00001"),
    )
    .await;
    call(
        &w.e.app,
        "POST",
        &a,
        Some(&w.b),
        Some(json!({"body_md": "trả lời có outbox"})),
        Some("ob-key-00001"),
    )
    .await;
    call(
        &w.e.app,
        "POST",
        &a,
        Some(&w.b),
        Some(json!({"body_md": "x"})),
        None,
    )
    .await;
    call(
        &w.e.app,
        "POST",
        &format!("/api/questions/{q}/comments"),
        Some(&w.b),
        Some(json!({"body": "bình luận outbox"})),
        None,
    )
    .await;
    assert_eq!(
        count(
            &w.e,
            "SELECT count(*) FROM outbox WHERE event_type='answer.created'"
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &w.e,
            "SELECT count(*) FROM outbox WHERE event_type='comment.created'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn cross_community_access_is_404_for_every_verb() {
    let Some(w) = world().await else { return };
    let q = new_q(&w.e, &w.a, w.x, "Câu hỏi riêng của community X").await;
    let a = new_a(&w.e, &w.b, q, "trả lời riêng của community X").await;
    let (_, cv) = call(
        &w.e.app,
        "POST",
        &format!("/api/questions/{q}/comments"),
        Some(&w.a),
        Some(json!({"body": "bình luận riêng X"})),
        None,
    )
    .await;
    let c = uid(&cv);
    let o = Some(&w.out);
    let b = Some(json!({"body_md": "người ngoài thử"}));
    let reason = Some(json!({"reason": "người ngoài thử"}));
    let cases: Vec<(&str, String, Option<Value>)> = vec![
        ("GET", format!("/api/questions/{q}"), None),
        (
            "PATCH",
            format!("/api/questions/{q}"),
            Some(json!({"title": "Người ngoài thử sửa"})),
        ),
        ("DELETE", format!("/api/questions/{q}"), reason.clone()),
        ("GET", format!("/api/questions/{q}/revisions"), None),
        ("GET", format!("/api/questions/{q}/answers"), None),
        ("POST", format!("/api/questions/{q}/answers"), b.clone()),
        ("GET", format!("/api/questions/{q}/comments"), None),
        (
            "POST",
            format!("/api/questions/{q}/comments"),
            Some(json!({"body": "người ngoài"})),
        ),
        ("PATCH", format!("/api/answers/{a}"), b),
        ("DELETE", format!("/api/answers/{a}"), reason.clone()),
        ("GET", format!("/api/answers/{a}/revisions"), None),
        ("GET", format!("/api/answers/{a}/comments"), None),
        (
            "POST",
            format!("/api/answers/{a}/comments"),
            Some(json!({"body": "người ngoài"})),
        ),
        ("DELETE", format!("/api/comments/{c}"), reason),
        ("GET", format!("/api/communities/{}/questions", w.x), None),
    ];
    for (m, uri, body) in cases {
        assert_eq!(
            call(&w.e.app, m, &uri, o, body, None).await.0,
            StatusCode::NOT_FOUND,
            "{m} {uri}"
        );
    }
    // Dữ liệu không bị thay đổi.
    assert_eq!(
        count(&w.e, "SELECT count(*) FROM questions WHERE status<>'open'").await,
        0
    );
    assert_eq!(
        count(&w.e, "SELECT count(*) FROM answers WHERE status<>'visible'").await,
        0
    );
    assert_eq!(
        count(
            &w.e,
            "SELECT count(*) FROM comments WHERE status<>'visible'"
        )
        .await,
        0
    );
    assert_eq!(count(&w.e, "SELECT count(*) FROM modlog").await, 0);
}
