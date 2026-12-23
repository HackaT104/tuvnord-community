#![allow(clippy::unwrap_used, clippy::expect_used)]
//! S3: vote (đua, tổng điểm), đáp án được chấp nhận, tag — qua HTTP + DB thật.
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
    a: Person,  // tác giả câu hỏi
    b: Person,  // tác giả câu trả lời
    c: Person,  // member khác
    ex: Person, // expert
    ad: Person, // admin
    ro: Person,
    out: Person,
    q: Uuid,
    ans: Uuid,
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
    let a = person(&e, "An", &[(x, "member", "full")]).await;
    let b = person(&e, "Bình", &[(x, "member", "full")]).await;
    let c = person(&e, "Cúc", &[(x, "member", "full")]).await;
    let ex = person(&e, "Chuyên gia", &[(x, "expert", "full")]).await;
    let ad = person(&e, "Admin", &[(x, "admin", "full")]).await;
    let ro = person(&e, "RO", &[(x, "member", "readonly")]).await;
    let out = person(&e, "Out", &[(y, "member", "full")]).await;
    let (st, v) = call(
        &e.app,
        "POST",
        &format!("/api/communities/{x}/questions"),
        Some(&a),
        Some(json!({"title": "Câu hỏi cho vote", "body_md": "nội dung"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let q = uid(&v);
    let (st, v) = call(
        &e.app,
        "POST",
        &format!("/api/questions/{q}/answers"),
        Some(&b),
        Some(json!({"body_md": "trả lời của Bình"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    let ans = uid(&v);
    Some(W {
        e,
        x,
        y,
        a,
        b,
        c,
        ex,
        ad,
        ro,
        out,
        q,
        ans,
    })
}

async fn sum_check(w: &W) {
    let (q, a): (i64, i64) = (
        sqlx::query_scalar("SELECT score::bigint - COALESCE((SELECT SUM(value) FROM question_votes WHERE question_id=$1),0) FROM questions WHERE id=$1").bind(w.q).fetch_one(&w.e.seeder).await.unwrap(),
        sqlx::query_scalar("SELECT score::bigint - COALESCE((SELECT SUM(value) FROM answer_votes WHERE answer_id=$1),0) FROM answers WHERE id=$1").bind(w.ans).fetch_one(&w.e.seeder).await.unwrap(),
    );
    assert_eq!((q, a), (0, 0), "score phải bằng tổng votes");
}

#[tokio::test]
async fn vote_rules_and_permissions() {
    let Some(w) = world().await else {
        eprintln!("SKIPPED s3 tests: env not set");
        return;
    };
    let qv = format!("/api/questions/{}/vote", w.q);
    let av = format!("/api/answers/{}/vote", w.ans);
    let put = |p: Option<&Person>, uri: &str, v: i64| {
        let (app, uri, p) = (
            w.e.app.clone(),
            uri.to_string(),
            p.map(|p| Person {
                cookie: p.cookie.clone(),
                id: p.id,
            }),
        );
        async move { call(&app, "PUT", &uri, p.as_ref(), Some(json!({"value": v}))).await }
    };
    // Upvote / đổi / hủy.
    let (st, v) = put(Some(&w.c), &qv, 1).await;
    assert_eq!(
        (st, v["score"].as_i64(), v["my_vote"].as_i64()),
        (StatusCode::OK, Some(1), Some(1))
    );
    assert_eq!(
        put(Some(&w.c), &qv, 1).await.1["score"],
        1,
        "lặp lại là idempotent"
    );
    assert_eq!(put(Some(&w.b), &qv, 1).await.1["score"], 2);
    assert_eq!(put(Some(&w.c), &qv, 0).await.1["score"], 1, "hủy vote");
    assert_eq!(
        put(Some(&w.c), &qv, 0).await.1["score"],
        1,
        "hủy lần 2 không đổi"
    );
    // Cấm tự vote (cả câu hỏi lẫn trả lời), kể cả hủy.
    assert_eq!(put(Some(&w.a), &qv, 1).await.0, StatusCode::FORBIDDEN);
    assert_eq!(put(Some(&w.b), &av, 1).await.0, StatusCode::FORBIDDEN);
    // Downvote chỉ Expert+.
    assert_eq!(put(Some(&w.c), &qv, -1).await.0, StatusCode::FORBIDDEN);
    let (st, v) = put(Some(&w.ex), &av, -1).await;
    assert_eq!((st, v["score"].as_i64()), (StatusCode::OK, Some(-1)));
    assert_eq!(
        put(Some(&w.ex), &av, 1).await.1["score"],
        1,
        "đổi từ -1 sang +1"
    );
    // Quyền khác.
    assert_eq!(put(Some(&w.ro), &qv, 1).await.0, StatusCode::FORBIDDEN);
    assert_eq!(put(Some(&w.out), &qv, 1).await.0, StatusCode::NOT_FOUND);
    assert_eq!(put(Some(&w.out), &av, 1).await.0, StatusCode::NOT_FOUND);
    assert_eq!(put(None, &qv, 1).await.0, StatusCode::UNAUTHORIZED);
    assert_eq!(
        put(Some(&w.c), &qv, 2).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        put(
            Some(&w.c),
            &format!("/api/questions/{}/vote", Uuid::new_v4()),
            1
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    // my-votes.
    let (st, mv) = call(
        &w.e.app,
        "GET",
        &format!("/api/questions/{}/my-votes", w.q),
        Some(&w.ex),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(mv["answers"][w.ans.to_string()], 1);
    assert_eq!(mv["question"], 0);
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            &format!("/api/questions/{}/my-votes", w.q),
            Some(&w.out),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    // Bài không còn mở ⇒ không vote.
    sqlx::query("UPDATE questions SET status='closed', close_reason='resolved' WHERE id=$1")
        .bind(w.q)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(put(Some(&w.c), &qv, 1).await.0, StatusCode::FORBIDDEN);
    sqlx::query("UPDATE questions SET status='open', close_reason=NULL WHERE id=$1")
        .bind(w.q)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    // Câu trả lời bị ẩn: người thường không thấy ⇒ 404; bị xóa ⇒ 404.
    sqlx::query("UPDATE answers SET status='hidden' WHERE id=$1")
        .bind(w.ans)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(put(Some(&w.c), &av, 1).await.0, StatusCode::NOT_FOUND);
    sqlx::query("UPDATE answers SET status='visible' WHERE id=$1")
        .bind(w.ans)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    sum_check(&w).await;
    let _ = w.y;
}

#[tokio::test]
async fn concurrent_votes_keep_score_equal_to_sum() {
    let Some(w) = world().await else { return };
    let mut people = vec![];
    for i in 0..12 {
        people.push(
            person(
                &w.e,
                &format!("V{i}"),
                &[(w.x, if i % 3 == 0 { "expert" } else { "member" }, "full")],
            )
            .await,
        );
    }
    // Mỗi người bắn nhiều request đồng thời với giá trị ngẫu nhiên (hợp lệ hoặc bị từ chối), cả hai đích.
    let mut hs = vec![];
    for (i, p) in people.iter().enumerate() {
        for round in 0..6 {
            let (app, p, q, a) = (
                w.e.app.clone(),
                Person {
                    cookie: p.cookie.clone(),
                    id: p.id,
                },
                w.q,
                w.ans,
            );
            hs.push(tokio::spawn(async move {
                let v = [1, -1, 0][(i * 7 + round * 5) % 3];
                let uri = if round % 2 == 0 {
                    format!("/api/questions/{q}/vote")
                } else {
                    format!("/api/answers/{a}/vote")
                };
                call(&app, "PUT", &uri, Some(&p), Some(json!({"value": v})))
                    .await
                    .0
            }));
        }
    }
    for h in hs {
        let st = h.await.unwrap();
        assert!(st == StatusCode::OK || st == StatusCode::FORBIDDEN, "{st}");
    }
    sum_check(&w).await;
    // Cùng một người, 8 upvote đồng thời ⇒ đúng 1 bản ghi.
    let mut hs = vec![];
    for _ in 0..8 {
        let (app, p, q) = (
            w.e.app.clone(),
            Person {
                cookie: w.c.cookie.clone(),
                id: w.c.id,
            },
            w.q,
        );
        hs.push(tokio::spawn(async move {
            call(
                &app,
                "PUT",
                &format!("/api/questions/{q}/vote"),
                Some(&p),
                Some(json!({"value": 1})),
            )
            .await
            .0
        }));
    }
    for h in hs {
        assert_eq!(h.await.unwrap(), StatusCode::OK);
    }
    let n: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM question_votes WHERE user_id=$1 AND question_id=$2",
    )
    .bind(w.c.id)
    .bind(w.q)
    .fetch_one(&w.e.seeder)
    .await
    .unwrap();
    assert_eq!(n, 1);
    sum_check(&w).await;
}

#[tokio::test]
async fn accept_answer_rules() {
    let Some(w) = world().await else { return };
    let acc = format!("/api/questions/{}/accepted-answer", w.q);
    let body = Some(json!({"answer_id": w.ans}));
    let accepted = |w: &W| {
        let (pool, q) = (w.e.seeder.clone(), w.q);
        async move {
            sqlx::query_scalar::<_, Option<Uuid>>(
                "SELECT accepted_answer_id FROM questions WHERE id=$1",
            )
            .bind(q)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    // Không đủ quyền: member khác, tác giả câu trả lời (không phải tác giả câu hỏi), readonly ⇒ 403; ngoài ⇒ 404; ẩn danh ⇒ 401.
    for p in [&w.c, &w.b, &w.ro] {
        assert_eq!(
            call(&w.e.app, "PUT", &acc, Some(p), body.clone()).await.0,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        call(&w.e.app, "PUT", &acc, Some(&w.out), body.clone())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&w.e.app, "PUT", &acc, None, body.clone()).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(accepted(&w).await, None);
    // Tác giả câu hỏi chấp nhận.
    assert_eq!(
        call(&w.e.app, "PUT", &acc, Some(&w.a), body.clone())
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(accepted(&w).await, Some(w.ans));
    assert_eq!(
        call(&w.e.app, "PUT", &acc, Some(&w.a), body.clone())
            .await
            .0,
        StatusCode::NO_CONTENT,
        "idempotent"
    );
    let ev: i64 =
        sqlx::query_scalar("SELECT count(*) FROM outbox WHERE event_type='answer.accepted'")
            .fetch_one(&w.e.seeder)
            .await
            .unwrap();
    assert_eq!(ev, 1, "chỉ phát sự kiện khi thực sự đổi");
    let (_, qv) = call(
        &w.e.app,
        "GET",
        &format!("/api/questions/{}", w.q),
        Some(&w.c),
        None,
    )
    .await;
    assert_eq!(qv["accepted_answer_id"], w.ans.to_string());
    // Expert thay bằng đáp án khác; câu trả lời của câu hỏi KHÁC ⇒ 404 (không accept chéo).
    let (_, v2) = call(
        &w.e.app,
        "POST",
        &format!("/api/questions/{}/answers", w.q),
        Some(&w.c),
        Some(json!({"body_md": "trả lời thứ hai"})),
    )
    .await;
    let ans2 = uid(&v2);
    assert_eq!(
        call(
            &w.e.app,
            "PUT",
            &acc,
            Some(&w.ex),
            Some(json!({"answer_id": ans2}))
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(accepted(&w).await, Some(ans2), "chọn lại thì thay thế");
    let (_, other_q) = call(
        &w.e.app,
        "POST",
        &format!("/api/communities/{}/questions", w.x),
        Some(&w.a),
        Some(json!({"title": "Một câu hỏi khác hẳn", "body_md": "nd"})),
    )
    .await;
    let (_, other_a) = call(
        &w.e.app,
        "POST",
        &format!("/api/questions/{}/answers", uid(&other_q)),
        Some(&w.b),
        Some(json!({"body_md": "trả lời câu khác"})),
    )
    .await;
    assert_eq!(
        call(
            &w.e.app,
            "PUT",
            &acc,
            Some(&w.a),
            Some(json!({"answer_id": uid(&other_a)}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &w.e.app,
            "PUT",
            &acc,
            Some(&w.a),
            Some(json!({"answer_id": Uuid::new_v4()}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(accepted(&w).await, Some(ans2));
    // Xóa câu trả lời được chấp nhận ⇒ bỏ chấp nhận.
    assert_eq!(
        call(
            &w.e.app,
            "DELETE",
            &format!("/api/answers/{ans2}"),
            Some(&w.c),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(accepted(&w).await, None);
    // Bỏ chấp nhận: quyền như chấp nhận.
    call(&w.e.app, "PUT", &acc, Some(&w.ad), body.clone()).await;
    assert_eq!(accepted(&w).await, Some(w.ans));
    assert_eq!(
        call(&w.e.app, "DELETE", &acc, Some(&w.c), None).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&w.e.app, "DELETE", &acc, Some(&w.out), None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(accepted(&w).await, Some(w.ans));
    assert_eq!(
        call(&w.e.app, "DELETE", &acc, Some(&w.a), None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(accepted(&w).await, None);
    // Câu trả lời bị ẩn không thể được chấp nhận; câu hỏi đã xóa ⇒ 403/404.
    sqlx::query("UPDATE answers SET status='hidden' WHERE id=$1")
        .bind(w.ans)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(
        call(&w.e.app, "PUT", &acc, Some(&w.a), body).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn tags_admin_only_validated_and_filterable() {
    let Some(w) = world().await else { return };
    let tags = format!("/api/communities/{}/tags", w.x);
    // Chỉ admin tạo tag.
    for p in [&w.c, &w.ex, &w.ro] {
        assert_eq!(
            call(
                &w.e.app,
                "POST",
                &tags,
                Some(p),
                Some(json!({"slug": "iso-27001", "name": "ISO 27001"}))
            )
            .await
            .0,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &tags,
            Some(&w.out),
            Some(json!({"slug": "iso-27001", "name": "ISO 27001"}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    for bad in ["ISO", "-x", "a b", "", "x_y", "é"] {
        assert_eq!(
            call(
                &w.e.app,
                "POST",
                &tags,
                Some(&w.ad),
                Some(json!({"slug": bad, "name": "n"}))
            )
            .await
            .0,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{bad:?}"
        );
    }
    let (st, t1) = call(
        &w.e.app,
        "POST",
        &tags,
        Some(&w.ad),
        Some(json!({"slug": "iso-27001", "name": "ISO 27001"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{t1}");
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &tags,
            Some(&w.ad),
            Some(json!({"slug": "iso-27001", "name": "Trùng"}))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    call(
        &w.e.app,
        "POST",
        &tags,
        Some(&w.ad),
        Some(json!({"slug": "an-toan", "name": "An toàn thông tin"})),
    )
    .await;
    let (st, l) = call(&w.e.app, "GET", &tags, Some(&w.c), None).await;
    assert_eq!((st, l.as_array().unwrap().len()), (StatusCode::OK, 2));
    assert_eq!(
        call(&w.e.app, "GET", &tags, Some(&w.out), None).await.0,
        StatusCode::NOT_FOUND
    );
    // Tag của community khác không dùng được ở đây.
    let tag_y: Uuid = Uuid::now_v7();
    sqlx::query("INSERT INTO tags(id, community_id, slug, name) VALUES ($1,$2,'chi-y','Chỉ Y')")
        .bind(tag_y)
        .bind(w.y)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    let qs = format!("/api/communities/{}/questions", w.x);
    let mk = |tags: Value| {
        let (app, qs, a) = (
            w.e.app.clone(),
            qs.clone(),
            Person {
                cookie: w.a.cookie.clone(),
                id: w.a.id,
            },
        );
        async move {
            call(
                &app,
                "POST",
                &qs,
                Some(&a),
                Some(json!({"title": "Câu hỏi có gắn tag", "body_md": "nd", "tags": tags})),
            )
            .await
        }
    };
    assert_eq!(
        mk(json!(["khong-co"])).await.0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "tag ngoài danh sách"
    );
    assert_eq!(
        mk(json!(["chi-y"])).await.0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "tag của community khác"
    );
    assert_eq!(
        mk(json!(["iso-27001", "an-toan", "a1", "a2", "a3", "a4"]))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "quá 5 tag"
    );
    let (st, q1) = mk(json!(["iso-27001", "iso-27001"])).await;
    assert_eq!(st, StatusCode::CREATED, "{q1}");
    assert_eq!(
        q1["tags"].as_array().unwrap().len(),
        1,
        "trùng slug được gộp"
    );
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM questions WHERE community_id=$1")
        .bind(w.x)
        .fetch_one(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(n, 2, "các lần bị từ chối không để lại câu hỏi (rollback)"); // 1 từ world() + q1
    // Lọc theo tag.
    let (_, l) = call(
        &w.e.app,
        "GET",
        &format!("{qs}?tag=iso-27001"),
        Some(&w.c),
        None,
    )
    .await;
    assert_eq!(l["items"].as_array().unwrap().len(), 1);
    assert_eq!(l["items"][0]["tags"][0]["name"], "ISO 27001");
    let (_, l) = call(
        &w.e.app,
        "GET",
        &format!("{qs}?tag=an-toan"),
        Some(&w.c),
        None,
    )
    .await;
    assert_eq!(l["items"].as_array().unwrap().len(), 0);
    // Sửa tag: tác giả OK; người khác 403; tag không hợp lệ 422.
    let qid = uid(&q1);
    let uri = format!("/api/questions/{qid}");
    let (st, v) = call(
        &w.e.app,
        "PATCH",
        &uri,
        Some(&w.a),
        Some(json!({"tags": ["an-toan"]})),
    )
    .await;
    assert_eq!(
        (st, v["tags"][0]["slug"].as_str()),
        (StatusCode::OK, Some("an-toan")),
        "{v}"
    );
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &uri,
            Some(&w.c),
            Some(json!({"tags": []}))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &uri,
            Some(&w.a),
            Some(json!({"tags": ["chi-y"]}))
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (_, v) = call(&w.e.app, "GET", &uri, Some(&w.c), None).await;
    assert_eq!(
        v["tags"][0]["slug"], "an-toan",
        "PATCH lỗi không đổi dữ liệu"
    );
    let (_, v) = call(
        &w.e.app,
        "PATCH",
        &uri,
        Some(&w.a),
        Some(json!({"tags": []})),
    )
    .await;
    assert_eq!(v["tags"].as_array().unwrap().len(), 0);
    // Xóa tag: chỉ admin; question_tags bị dọn.
    call(
        &w.e.app,
        "PATCH",
        &uri,
        Some(&w.a),
        Some(json!({"tags": ["an-toan"]})),
    )
    .await;
    let tid = uid(&t1);
    assert_eq!(
        call(
            &w.e.app,
            "DELETE",
            &format!("/api/tags/{tid}"),
            Some(&w.ex),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &w.e.app,
            "DELETE",
            &format!("/api/tags/{tid}"),
            Some(&w.out),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (_, l) = call(&w.e.app, "GET", &tags, Some(&w.c), None).await;
    let an_toan = l
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["slug"] == "an-toan")
        .map(uid)
        .unwrap();
    assert_eq!(
        call(
            &w.e.app,
            "DELETE",
            &format!("/api/tags/{an_toan}"),
            Some(&w.ad),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let (_, v) = call(&w.e.app, "GET", &uri, Some(&w.c), None).await;
    assert_eq!(v["tags"].as_array().unwrap().len(), 0);
    // Idempotency-Key tính cả tag.
    let _ = tag_y;
}
