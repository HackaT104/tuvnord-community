#![allow(clippy::unwrap_used, clippy::expect_used)]
//! S4: diễn đàn qua HTTP + DB thật.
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
    a: Person,
    b: Person,
    ex: Person,
    m: Person,
    ad: Person,
    ro: Person,
    out: Person,
    cat: Uuid,     // everyone
    cat_exp: Uuid, // experts
    cat_staff: Uuid,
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
    let ex = person(&e, "Chuyên gia", &[(x, "expert", "full")]).await;
    let m = person(&e, "Mod", &[(x, "moderator", "full")]).await;
    let ad = person(&e, "Admin", &[(x, "admin", "full")]).await;
    let ro = person(&e, "RO", &[(x, "member", "readonly")]).await;
    let out = person(&e, "Out", &[(y, "member", "full")]).await;
    let mut ids = vec![];
    for (slug, posting) in [
        ("chung", "everyone"),
        ("chuyen-gia", "experts"),
        ("ban-quan-tri", "staff"),
    ] {
        let (st, v) = call(
            &e.app,
            "POST",
            &format!("/api/communities/{x}/categories"),
            Some(&ad),
            Some(json!({"slug": slug, "name": slug, "posting": posting})),
            None,
        )
        .await;
        assert_eq!(st, StatusCode::CREATED, "{v}");
        ids.push(uid(&v));
    }
    Some(W {
        e,
        x,
        y,
        a,
        b,
        ex,
        m,
        ad,
        ro,
        out,
        cat: ids[0],
        cat_exp: ids[1],
        cat_staff: ids[2],
    })
}

async fn topic(w: &W, p: &Person, title: &str) -> Uuid {
    let (st, v) = call(
        &w.e.app,
        "POST",
        &format!("/api/categories/{}/topics", w.cat),
        Some(p),
        Some(json!({"title": title, "body_md": "bài đầu tiên"})),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    uid(&v)
}

async fn count(w: &W, sql: &str) -> i64 {
    sqlx::query_scalar(sql)
        .fetch_one(&w.e.seeder)
        .await
        .unwrap()
}

#[tokio::test]
async fn categories_admin_only_two_levels() {
    let Some(w) = world().await else {
        eprintln!("SKIPPED s4 tests: env not set");
        return;
    };
    let url = format!("/api/communities/{}/categories", w.x);
    let body = json!({"slug": "moi", "name": "Mới"});
    for p in [&w.a, &w.ex, &w.m, &w.ro] {
        assert_eq!(
            call(&w.e.app, "POST", &url, Some(p), Some(body.clone()), None)
                .await
                .0,
            StatusCode::FORBIDDEN
        );
    }
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &url,
            Some(&w.out),
            Some(body.clone()),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&w.e.app, "POST", &url, None, Some(body.clone()), None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    let (st, c) = call(
        &w.e.app,
        "POST",
        &url,
        Some(&w.ad),
        Some(body.clone()),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &url,
            Some(&w.ad),
            Some(body.clone()),
            None
        )
        .await
        .0,
        StatusCode::CONFLICT,
        "trùng slug cấp gốc (parent NULL) vẫn bị chặn"
    );
    let (st, child) = call(
        &w.e.app,
        "POST",
        &url,
        Some(&w.ad),
        Some(json!({"slug": "moi", "name": "Con", "parent_id": c["id"]})),
        None,
    )
    .await;
    assert_eq!(
        st,
        StatusCode::CREATED,
        "cùng slug nhưng khác cha thì hợp lệ"
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &url,
            Some(&w.ad),
            Some(json!({"slug": "chau", "name": "Cháu", "parent_id": child["id"]})),
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "tối đa 2 cấp"
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &url,
            Some(&w.ad),
            Some(json!({"slug": "x1", "name": "n", "posting": "ai-cung-duoc"})),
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
            &url,
            Some(&w.ad),
            Some(json!({"slug": "Bad Slug", "name": "n"})),
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let y_cat: Uuid = Uuid::now_v7();
    sqlx::query("INSERT INTO categories(id, community_id, slug, name) VALUES ($1,$2,'y','Y')")
        .bind(y_cat)
        .bind(w.y)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &url,
            Some(&w.ad),
            Some(json!({"slug": "cheo", "name": "n", "parent_id": y_cat})),
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "cha thuộc community khác"
    );
    let (st, l) = call(&w.e.app, "GET", &url, Some(&w.a), None, None).await;
    // 5 vừa tạo và chuyên mục mặc định.
    assert_eq!((st, l.as_array().unwrap().len()), (StatusCode::OK, 6));
    assert_eq!(
        call(&w.e.app, "GET", &url, Some(&w.out), None, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    // Hai admin tạo cùng slug đồng thời ⇒ đúng 1 bản ghi.
    let mut hs = vec![];
    for _ in 0..6 {
        let (app, p, url) = (
            w.e.app.clone(),
            Person {
                cookie: w.ad.cookie.clone(),
                id: w.ad.id,
            },
            url.clone(),
        );
        hs.push(tokio::spawn(async move {
            call(
                &app,
                "POST",
                &url,
                Some(&p),
                Some(json!({"slug": "dua", "name": "Đua"})),
                None,
            )
            .await
            .0
        }));
    }
    let mut created = 0;
    for h in hs {
        match h.await.unwrap() {
            StatusCode::CREATED => created += 1,
            StatusCode::CONFLICT => {}
            s => panic!("{s}"),
        }
    }
    assert_eq!(created, 1);
}

#[tokio::test]
async fn topic_creation_permissions_and_idempotency() {
    let Some(w) = world().await else { return };
    let url = |c: Uuid| format!("/api/categories/{c}/topics");
    let b = || Some(json!({"title": "Tiêu đề chủ đề", "body_md": "nội dung **đậm**"}));
    let (st, v) = call(&w.e.app, "POST", &url(w.cat), Some(&w.a), b(), None).await;
    assert_eq!(st, StatusCode::CREATED, "{v}");
    assert_eq!(v["post_count"], 1);
    let tid = uid(&v);
    let (_, ps) = call(
        &w.e.app,
        "GET",
        &format!("/api/topics/{tid}/posts"),
        Some(&w.b),
        None,
        None,
    )
    .await;
    assert_eq!(ps["items"][0]["post_number"], 1);
    assert!(
        ps["items"][0]["body_html"]
            .as_str()
            .unwrap()
            .contains("<strong>đậm</strong>")
    );
    // posting levels.
    assert_eq!(
        call(&w.e.app, "POST", &url(w.cat_exp), Some(&w.a), b(), None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&w.e.app, "POST", &url(w.cat_exp), Some(&w.ex), b(), None)
            .await
            .0,
        StatusCode::CREATED
    );
    assert_eq!(
        call(&w.e.app, "POST", &url(w.cat_staff), Some(&w.ex), b(), None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&w.e.app, "POST", &url(w.cat_staff), Some(&w.m), b(), None)
            .await
            .0,
        StatusCode::CREATED
    );
    assert_eq!(
        call(&w.e.app, "POST", &url(w.cat), Some(&w.ro), b(), None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&w.e.app, "POST", &url(w.cat), Some(&w.out), b(), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &url(Uuid::new_v4()),
            Some(&w.a),
            b(),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&w.e.app, "POST", &url(w.cat), None, b(), None).await.0,
        StatusCode::UNAUTHORIZED
    );
    for bad in [
        json!({"title": "ngắn", "body_md": "x"}),
        json!({"title": "Tiêu đề hợp lệ", "body_md": "  "}),
        json!({"title": "a".repeat(201), "body_md": "x"}),
    ] {
        assert_eq!(
            call(&w.e.app, "POST", &url(w.cat), Some(&w.a), Some(bad), None)
                .await
                .0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    }
    // Idempotency.
    let (s1, v1) = call(
        &w.e.app,
        "POST",
        &url(w.cat),
        Some(&w.b),
        b(),
        Some("topic-key-01"),
    )
    .await;
    let (s2, v2) = call(
        &w.e.app,
        "POST",
        &url(w.cat),
        Some(&w.b),
        b(),
        Some("topic-key-01"),
    )
    .await;
    assert_eq!(
        (s1, s2, uid(&v1)),
        (StatusCode::CREATED, StatusCode::OK, uid(&v2))
    );
    assert_eq!(count(&w, "SELECT count(*) FROM topics WHERE author_id=(SELECT id FROM users WHERE display_name='Bình')").await, 1);
    // Ghim xuất hiện trước, mới nhất trước; phân trang keyset qua cả hai nhóm.
    let mut ids = vec![];
    for i in 0..4 {
        ids.push(topic(&w, &w.a, &format!("Chủ đề thường số {i}")).await);
    }
    let pinned = ids[0];
    let (st, v) = call(
        &w.e.app,
        "PATCH",
        &format!("/api/topics/{pinned}"),
        Some(&w.m),
        Some(json!({"pinned": true, "reason": "Quan trọng"})),
        None,
    )
    .await;
    assert_eq!(
        (st, v["pinned"].clone()),
        (StatusCode::OK, json!(true)),
        "{v}"
    );
    let base = format!("/api/communities/{}/topics", w.x);
    let (mut seen, mut cur) = (vec![], None::<String>);
    loop {
        let uri = cur.as_ref().map_or(format!("{base}?limit=2"), |c| {
            format!("{base}?limit=2&cursor={c}")
        });
        let (st, v) = call(&w.e.app, "GET", &uri, Some(&w.b), None, None).await;
        assert_eq!(st, StatusCode::OK, "{v}");
        seen.extend(v["items"].as_array().unwrap().iter().map(uid));
        match v["next_cursor"].as_str() {
            Some(c) => cur = Some(c.into()),
            None => break,
        }
    }
    assert_eq!(seen.len(), 8, "đủ 8 topic, không trùng");
    assert_eq!(
        seen.iter().collect::<std::collections::HashSet<_>>().len(),
        8
    );
    assert_eq!(seen[0], pinned, "topic ghim đứng đầu");
    assert_eq!(seen[1], ids[3], "rồi tới topic mới hoạt động nhất");
    let (_, v) = call(
        &w.e.app,
        "GET",
        &format!("{base}?category_id={}", w.cat_staff),
        Some(&w.a),
        None,
        None,
    )
    .await;
    assert_eq!(v["items"].as_array().unwrap().len(), 1, "lọc theo category");
    assert_eq!(
        call(&w.e.app, "GET", &base, Some(&w.out), None, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            &format!("{base}?cursor=%%%"),
            Some(&w.a),
            None,
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
}

#[tokio::test]
async fn posts_numbering_replies_close_and_visibility() {
    let Some(w) = world().await else { return };
    let t = topic(&w, &w.a, "Chủ đề để thử bài viết").await;
    let posts = format!("/api/topics/{t}/posts");
    let (st, p2) = call(
        &w.e.app,
        "POST",
        &posts,
        Some(&w.b),
        Some(json!({"body_md": "trả lời bài 1", "reply_to_post_number": 1})),
        None,
    )
    .await;
    assert_eq!(
        (
            st,
            p2["post_number"].clone(),
            p2["reply_to_post_number"].clone()
        ),
        (StatusCode::CREATED, json!(2), json!(1)),
        "{p2}"
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &posts,
            Some(&w.b),
            Some(json!({"body_md": "x", "reply_to_post_number": 9})),
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "reply tới post không tồn tại"
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &posts,
            Some(&w.b),
            Some(json!({"body_md": "x", "reply_to_post_number": 0})),
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        count(
            &w,
            &format!("SELECT post_count::bigint FROM topics WHERE id='{t}'")
        )
        .await,
        2,
        "lần lỗi không tiêu số post_number (rollback)"
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &posts,
            Some(&w.ro),
            Some(json!({"body_md": "chỉ đọc"})),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &posts,
            Some(&w.out),
            Some(json!({"body_md": "người ngoài"})),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    // Idempotency.
    let k = Some("post-key-001");
    let (s1, v1) = call(
        &w.e.app,
        "POST",
        &posts,
        Some(&w.b),
        Some(json!({"body_md": "một lần thôi"})),
        k,
    )
    .await;
    let (s2, v2) = call(
        &w.e.app,
        "POST",
        &posts,
        Some(&w.b),
        Some(json!({"body_md": "một lần thôi"})),
        k,
    )
    .await;
    assert_eq!(
        (s1, s2, uid(&v1)),
        (StatusCode::CREATED, StatusCode::OK, uid(&v2))
    );
    assert_eq!(
        count(
            &w,
            &format!("SELECT post_count::bigint FROM topics WHERE id='{t}'")
        )
        .await,
        3
    );
    // Đóng topic: cần quyền staff + lý do; member bị từ chối, staff vẫn đăng được.
    let tu = format!("/api/topics/{t}");
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &tu,
            Some(&w.a),
            Some(json!({"status": "closed", "reason": "tôi muốn"})),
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
            &tu,
            Some(&w.m),
            Some(json!({"status": "closed"})),
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "thiếu lý do"
    );
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &tu,
            Some(&w.m),
            Some(json!({"status": "archived", "reason": "xx xx"})),
            None
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &tu,
            Some(&w.m),
            Some(json!({"status": "closed", "reason": "Hết hạn thảo luận"})),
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
            &tu,
            Some(&w.m),
            Some(json!({"status": "closed", "reason": "Hết hạn thảo luận"})),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        count(&w, "SELECT count(*) FROM modlog WHERE kind='close'").await,
        1,
        "không ghi modlog khi không đổi"
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &posts,
            Some(&w.b),
            Some(json!({"body_md": "sau khi đóng"})),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &posts,
            Some(&w.m),
            Some(json!({"body_md": "mod vẫn đăng được"})),
            None
        )
        .await
        .0,
        StatusCode::CREATED
    );
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &tu,
            Some(&w.m),
            Some(json!({"status": "open", "reason": "Mở lại"})),
            None
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        count(&w, "SELECT count(*) FROM modlog WHERE kind='reopen'").await,
        1
    );
    assert_eq!(
        call(
            &w.e.app,
            "POST",
            &posts,
            Some(&w.b),
            Some(json!({"body_md": "mở lại rồi"})),
            None
        )
        .await
        .0,
        StatusCode::CREATED
    );
    // Sửa & revision; xóa tác giả = deleted, staff = removed (+modlog).
    let pid = uid(&p2);
    let pu = format!("/api/posts/{pid}");
    assert_eq!(
        call(
            &w.e.app,
            "PATCH",
            &pu,
            Some(&w.b),
            Some(json!({"body_md": "đã sửa"})),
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
            &pu,
            Some(&w.a),
            Some(json!({"body_md": "kẻ khác sửa"})),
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
            &pu,
            Some(&w.out),
            Some(json!({"body_md": "người ngoài"})),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let (_, revs) = call(
        &w.e.app,
        "GET",
        &format!("{pu}/revisions"),
        Some(&w.a),
        None,
        None,
    )
    .await;
    assert_eq!(revs.as_array().unwrap().len(), 2);
    assert_eq!(
        call(&w.e.app, "DELETE", &pu, Some(&w.b), None, None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        count(
            &w,
            &format!("SELECT count(*) FROM posts WHERE id='{pid}' AND status='deleted'")
        )
        .await,
        1
    );
    assert_eq!(
        count(&w, "SELECT count(*) FROM modlog WHERE target_kind='post'").await,
        0
    );
    let (_, p5) = call(
        &w.e.app,
        "POST",
        &posts,
        Some(&w.b),
        Some(json!({"body_md": "bài sẽ bị mod gỡ"})),
        None,
    )
    .await;
    let p5u = format!("/api/posts/{}", uid(&p5));
    assert_eq!(
        call(&w.e.app, "DELETE", &p5u, Some(&w.m), None, None)
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(
            &w.e.app,
            "DELETE",
            &p5u,
            Some(&w.m),
            Some(json!({"reason": "Quảng cáo trá hình"})),
            None
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        count(
            &w,
            &format!(
                "SELECT count(*) FROM posts WHERE id='{}' AND status='removed'",
                uid(&p5)
            )
        )
        .await,
        1
    );
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM modlog WHERE target_kind='post' AND kind='remove'"
        )
        .await,
        1
    );
    // Hiển thị: member không thấy deleted/removed; staff thấy; hidden chỉ tác giả+staff.
    let n = |p: &Person| {
        let (app, uri, p) = (
            w.e.app.clone(),
            posts.clone(),
            Person {
                cookie: p.cookie.clone(),
                id: p.id,
            },
        );
        async move {
            call(&app, "GET", &uri, Some(&p), None, None).await.1["items"]
                .as_array()
                .unwrap()
                .len()
        }
    };
    let total = count(
        &w,
        &format!("SELECT count(*) FROM posts WHERE topic_id='{t}'"),
    )
    .await as usize;
    assert_eq!(n(&w.a).await, total - 2);
    assert_eq!(n(&w.m).await, total);
    sqlx::query("UPDATE posts SET status='hidden' WHERE topic_id=$1 AND post_number=1")
        .bind(t)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(n(&w.b).await, total - 3, "hidden: người khác không thấy");
    assert_eq!(n(&w.a).await, total - 2, "hidden: tác giả vẫn thấy");
    // Phân trang theo post_number.
    let (_, pg) = call(
        &w.e.app,
        "GET",
        &format!("{posts}?limit=2"),
        Some(&w.m),
        None,
        None,
    )
    .await;
    assert_eq!(pg["items"].as_array().unwrap().len(), 2);
    let after = pg["next_after"].as_i64().unwrap();
    let (_, pg2) = call(
        &w.e.app,
        "GET",
        &format!("{posts}?limit=2&after={after}"),
        Some(&w.m),
        None,
        None,
    )
    .await;
    assert_eq!(pg2["items"][0]["post_number"].as_i64().unwrap(), after + 1);
}

#[tokio::test]
async fn concurrent_posts_get_contiguous_numbers() {
    let Some(w) = world().await else { return };
    let t = topic(&w, &w.a, "Chủ đề nhiều người cùng đăng").await;
    let mut people = vec![];
    for i in 0..15 {
        people.push(person(&w.e, &format!("P{i}"), &[(w.x, "member", "full")]).await);
    }
    let mut hs = vec![];
    for (i, p) in people.into_iter().enumerate() {
        let app = w.e.app.clone();
        hs.push(tokio::spawn(async move {
            call(
                &app,
                "POST",
                &format!("/api/topics/{t}/posts"),
                Some(&p),
                Some(json!({"body_md": format!("bài đồng thời {i}")})),
                None,
            )
            .await
            .0
        }));
    }
    for h in hs {
        assert_eq!(h.await.unwrap(), StatusCode::CREATED);
    }
    let nums: Vec<i32> =
        sqlx::query_scalar("SELECT post_number FROM posts WHERE topic_id=$1 ORDER BY post_number")
            .bind(t)
            .fetch_all(&w.e.seeder)
            .await
            .unwrap();
    assert_eq!(
        nums,
        (1..=16).collect::<Vec<_>>(),
        "liên tục, không trùng, không hở"
    );
    assert_eq!(
        count(
            &w,
            &format!("SELECT post_count::bigint FROM topics WHERE id='{t}'")
        )
        .await,
        16
    );
}

#[tokio::test]
async fn likes_bookmarks_and_state() {
    let Some(w) = world().await else { return };
    let t = topic(&w, &w.a, "Chủ đề để thích và đánh dấu").await;
    let (_, ps) = call(
        &w.e.app,
        "GET",
        &format!("/api/topics/{t}/posts"),
        Some(&w.a),
        None,
        None,
    )
    .await;
    let pid = uid(&ps["items"][0]);
    let like = format!("/api/posts/{pid}/like");
    let (st, v) = call(&w.e.app, "PUT", &like, Some(&w.b), None, None).await;
    assert_eq!(
        (st, v["like_count"].clone(), v["liked"].clone()),
        (StatusCode::OK, json!(1), json!(true))
    );
    assert_eq!(
        call(&w.e.app, "PUT", &like, Some(&w.b), None, None).await.1["like_count"],
        1,
        "idempotent"
    );
    assert_eq!(
        call(&w.e.app, "PUT", &like, Some(&w.a), None, None).await.0,
        StatusCode::FORBIDDEN,
        "tự like"
    );
    assert_eq!(
        call(&w.e.app, "PUT", &like, Some(&w.ro), None, None)
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(&w.e.app, "PUT", &like, Some(&w.out), None, None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&w.e.app, "PUT", &like, None, None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    let (_, v) = call(&w.e.app, "DELETE", &like, Some(&w.b), None, None).await;
    assert_eq!(v["like_count"], 0);
    assert_eq!(
        call(&w.e.app, "DELETE", &like, Some(&w.b), None, None)
            .await
            .1["like_count"],
        0,
        "bỏ like lần 2 không âm"
    );
    // Đua: 10 người like + người đã like bấm lặp.
    let mut people = vec![];
    for i in 0..10 {
        people.push(person(&w.e, &format!("L{i}"), &[(w.x, "member", "full")]).await);
    }
    let mut hs = vec![];
    for p in &people {
        for _ in 0..3 {
            let (app, p, like) = (
                w.e.app.clone(),
                Person {
                    cookie: p.cookie.clone(),
                    id: p.id,
                },
                like.clone(),
            );
            hs.push(tokio::spawn(async move {
                call(&app, "PUT", &like, Some(&p), None, None).await.0
            }));
        }
    }
    for h in hs {
        assert_eq!(h.await.unwrap(), StatusCode::OK);
    }
    let (rows, cnt): (i64, i64) = (
        count(
            &w,
            &format!("SELECT count(*) FROM post_likes WHERE post_id='{pid}'"),
        )
        .await,
        count(
            &w,
            &format!("SELECT like_count::bigint FROM posts WHERE id='{pid}'"),
        )
        .await,
    );
    assert_eq!((rows, cnt), (10, 10), "like_count = số bản ghi");
    // Bookmark + trạng thái.
    let bm = format!("/api/topics/{t}/bookmark");
    assert_eq!(
        call(&w.e.app, "PUT", &bm, Some(&w.b), None, None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&w.e.app, "PUT", &bm, Some(&w.b), None, None).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        call(&w.e.app, "PUT", &bm, Some(&w.out), None, None).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(count(&w, "SELECT count(*) FROM bookmarks").await, 1);
    let (_, st) = call(
        &w.e.app,
        "GET",
        &format!("/api/topics/{t}/my-state"),
        Some(&w.b),
        None,
        None,
    )
    .await;
    assert_eq!(st["bookmarked"], true);
    assert_eq!(
        st["liked_post_ids"].as_array().unwrap().len(),
        0,
        "Bình đã bỏ like"
    );
    let (_, st) = call(
        &w.e.app,
        "GET",
        &format!("/api/topics/{t}/my-state"),
        Some(&people[0]),
        None,
        None,
    )
    .await;
    assert_eq!(
        (st["bookmarked"].clone(), st["liked_post_ids"][0].clone()),
        (json!(false), json!(pid.to_string()))
    );
    assert_eq!(
        call(&w.e.app, "DELETE", &bm, Some(&w.b), None, None)
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(count(&w, "SELECT count(*) FROM bookmarks").await, 0);
    // Bài không còn hiển thị thì không like được.
    sqlx::query("UPDATE posts SET status='removed' WHERE id=$1")
        .bind(pid)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(
        call(&w.e.app, "PUT", &like, Some(&w.b), None, None).await.0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn cross_community_is_404_for_every_forum_verb() {
    let Some(w) = world().await else { return };
    let t = topic(&w, &w.a, "Chủ đề riêng của community X").await;
    let (_, ps) = call(
        &w.e.app,
        "GET",
        &format!("/api/topics/{t}/posts"),
        Some(&w.a),
        None,
        None,
    )
    .await;
    let pid = uid(&ps["items"][0]);
    let o = Some(&w.out);
    let r = Some(json!({"reason": "người ngoài thử"}));
    let cases: Vec<(&str, String, Option<Value>)> = vec![
        ("GET", format!("/api/communities/{}/topics", w.x), None),
        ("GET", format!("/api/communities/{}/categories", w.x), None),
        (
            "POST",
            format!("/api/categories/{}/topics", w.cat),
            Some(json!({"title": "Người ngoài thử", "body_md": "x"})),
        ),
        ("GET", format!("/api/topics/{t}"), None),
        (
            "PATCH",
            format!("/api/topics/{t}"),
            Some(json!({"pinned": true, "reason": "người ngoài"})),
        ),
        ("GET", format!("/api/topics/{t}/posts"), None),
        (
            "POST",
            format!("/api/topics/{t}/posts"),
            Some(json!({"body_md": "người ngoài"})),
        ),
        ("PUT", format!("/api/topics/{t}/bookmark"), None),
        ("GET", format!("/api/topics/{t}/my-state"), None),
        (
            "PATCH",
            format!("/api/posts/{pid}"),
            Some(json!({"body_md": "người ngoài"})),
        ),
        ("DELETE", format!("/api/posts/{pid}"), r),
        ("GET", format!("/api/posts/{pid}/revisions"), None),
        ("PUT", format!("/api/posts/{pid}/like"), None),
    ];
    for (m, uri, body) in cases {
        assert_eq!(
            call(&w.e.app, m, &uri, o, body, None).await.0,
            StatusCode::NOT_FOUND,
            "{m} {uri}"
        );
    }
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM topics WHERE pinned OR status<>'open'"
        )
        .await,
        0
    );
    assert_eq!(
        count(
            &w,
            "SELECT count(*) FROM posts WHERE status<>'visible' OR like_count<>0"
        )
        .await,
        0
    );
    assert_eq!(count(&w, "SELECT count(*) FROM modlog").await, 0);
}

/// Cộng đồng do đồng bộ LMS tự tạo: thành viên thường mở được thảo luận ngay, không cần quản trị viên làm gì trước.
#[tokio::test]
async fn communities_created_from_lms_have_a_default_category() {
    let Some(e) = setup().await else {
        eprintln!("SKIPPED s4 tests: env not set");
        return;
    };
    let mut who = ident(true);
    who.enrollments = vec![community_api::lms::Enrollment {
        course_id: "k-1".into(),
        course_name: "ISO 27001".into(),
        role: "learner".into(),
        active: true,
    }];
    for _ in 0..2 {
        services::community::sync_user(&e.db, &who).await.unwrap();
    }
    let ids: Vec<(Uuid, String)> = sqlx::query_as("SELECT id, kind FROM communities")
        .fetch_all(&e.seeder)
        .await
        .unwrap();
    assert_eq!(ids.len(), 2, "cộng đồng chung và khóa học");
    for (c, kind) in ids {
        // Đăng nhập là đã vào cộng đồng chung.
        let m = [(c, "member", "full")];
        let p = person(&e, "An", if kind == "global" { &[] } else { &m }).await;
        let url = format!("/api/communities/{c}/categories");
        let (st, v) = call(&e.app, "GET", &url, Some(&p), None, None).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(v.as_array().unwrap().len(), 1, "{v}");
        assert_eq!(v[0]["name"], "Thảo luận chung");
        let url = format!("/api/categories/{}/topics", uid(&v[0]));
        let body = json!({"title": "Chủ đề đầu tiên", "body_md": "Xin chào"});
        let (st, v) = call(&e.app, "POST", &url, Some(&p), Some(body), None).await;
        assert_eq!(st, StatusCode::CREATED, "{v}");
    }
}
