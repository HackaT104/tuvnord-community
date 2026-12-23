#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Bảng tin và khối nổi bật: đúng phạm vi thành viên, không lộ nội dung không công khai, phân trang không sót/lặp.
mod common;
use axum::http::StatusCode as S;
use common::*;
use serde_json::Value;
use uuid::Uuid;

async fn fetch(e: &Env, uri: &str, p: &Person) -> (S, Value) {
    let (st, _, t) = send(&e.app, get(uri, Some(&p.cookie))).await;
    (st, serde_json::from_str(&t).unwrap_or(Value::Null))
}
async fn question(e: &Env, c: Uuid, by: &Person, title: &str, status: &str, mins: i32) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query("INSERT INTO questions(id,community_id,author_id,title,body_md,body_html,status,created_at,last_activity_at,close_reason)
        VALUES ($1,$2,$3,$4,'Xem **[tài liệu](https://x.test/a)** `này`','<p>x</p>',$5,now()-make_interval(mins=>$6),now()-make_interval(mins=>$6),CASE WHEN $5='closed' THEN 'other' END)")
        .bind(id).bind(c).bind(by.id).bind(title).bind(status).bind(mins).execute(&e.seeder).await.unwrap();
    id
}
async fn topic(e: &Env, c: Uuid, by: &Person, title: &str, status: &str, mins: i32) -> Uuid {
    let (id, cat) = (Uuid::now_v7(), Uuid::now_v7());
    sqlx::query("INSERT INTO categories(id,community_id,slug,name,posting) VALUES ($1,$2,$3,'K','everyone')")
        .bind(cat).bind(c).bind(format!("k-{}", id.simple())).execute(&e.seeder).await.unwrap();
    sqlx::query("INSERT INTO topics(id,community_id,category_id,author_id,title,status,post_count,created_at,last_post_at)
        VALUES ($1,$2,$3,$4,$5,$6,3,now()-make_interval(mins=>$7),now()-make_interval(mins=>$7))")
        .bind(id).bind(c).bind(cat).bind(by.id).bind(title).bind(status).bind(mins).execute(&e.seeder).await.unwrap();
    sqlx::query("INSERT INTO posts(id,topic_id,community_id,post_number,author_id,body_md,body_html) VALUES ($1,$2,$3,1,$4,'mở đầu','<p>x</p>')")
        .bind(Uuid::now_v7()).bind(id).bind(c).bind(by.id).execute(&e.seeder).await.unwrap();
    id
}
fn titles(v: &Value) -> Vec<String> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["title"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn feed_scope_visibility_and_paging() {
    let Some(e) = setup().await else {
        eprintln!("SKIPPED: env not set");
        return;
    };
    let (x, y, z) = (
        community(&e.seeder, "x").await,
        community(&e.seeder, "y").await,
        community(&e.seeder, "z").await,
    );
    let a = person(
        &e,
        "An",
        &[(x, "member", "full"), (y, "member", "readonly")],
    )
    .await;
    let m = person(&e, "Mod", &[(x, "admin", "full"), (z, "admin", "full")]).await;
    question(&e, x, &a, "cau hoi 1", "open", 10).await;
    let t = topic(&e, y, &a, "chu de 2", "open", 20).await;
    question(&e, y, &a, "cau hoi 3", "closed", 30).await;
    topic(&e, x, &a, "chu de 4", "archived", 40).await;
    question(&e, z, &m, "bi mat z", "open", 1).await;
    topic(&e, z, &m, "bi mat z", "open", 1).await;
    for st in ["pending", "hidden", "deleted"] {
        question(&e, x, &a, "khong duoc thay", st, 1).await;
        topic(&e, x, &a, "khong duoc thay", st, 1).await;
    }
    let all = ["cau hoi 1", "chu de 2", "cau hoi 3", "chu de 4"];
    let (st, v) = fetch(&e, "/api/feed", &a).await;
    assert_eq!(
        (st, titles(&v)),
        (S::OK, all.map(String::from).to_vec()),
        "{v}"
    );
    assert_eq!(v["items"][0]["excerpt"], "Xem tài liệu này");
    assert_eq!(
        (&v["items"][1]["excerpt"], &v["items"][1]["reply_count"]),
        (&"mở đầu".into(), &2.into())
    );

    // Phân trang từng dòng: không sót, không lặp, kể cả khi xen hai loại.
    let (mut got, mut cur) = (vec![], String::new());
    for _ in 0..10 {
        let (_, p) = fetch(&e, &format!("/api/feed?limit=1{cur}"), &a).await;
        got.extend(titles(&p));
        let Some(c) = p["next_cursor"].as_str() else {
            break;
        };
        cur = format!("&cursor={c}");
    }
    assert_eq!(got, all);

    let (_, v) = fetch(&e, "/api/feed?kind=topic", &a).await;
    assert_eq!(titles(&v), ["chu de 2", "chu de 4"]);
    let (_, v) = fetch(&e, &format!("/api/feed?community_id={x}"), &a).await;
    assert_eq!(titles(&v), ["cau hoi 1", "chu de 4"]);
    for uri in [
        format!("/api/feed?community_id={z}"),
        format!("/api/feed/highlights?community_id={z}"),
    ] {
        assert_eq!(fetch(&e, &uri, &a).await.0, S::NOT_FOUND);
    }
    assert_eq!(
        fetch(&e, "/api/feed?kind=xyz", &a).await.0,
        S::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        send(&e.app, get("/api/feed", None)).await.0,
        S::UNAUTHORIZED
    );
    assert_eq!(
        send(&e.app, get("/api/feed/highlights", None)).await.0,
        S::UNAUTHORIZED
    );

    // Bài mở đầu bị gỡ ⇒ không còn trích đoạn, kể cả với quản trị.
    sqlx::query("UPDATE posts SET status = 'removed' WHERE topic_id = $1")
        .bind(t)
        .execute(&e.seeder)
        .await
        .unwrap();
    let (_, v) = fetch(&e, "/api/feed?kind=topic", &a).await;
    assert_eq!(v["items"][0]["excerpt"], Value::Null);

    // Bị đình chỉ ở x ⇒ không còn thấy nội dung của x; cộng đồng đã đóng cũng vậy (RLS không chặn hai trường hợp này).
    sqlx::query("INSERT INTO user_sanctions(user_id,community_id,kind,reason,created_by) VALUES ($1,$2,'suspend','test',$3)")
        .bind(a.id).bind(x).bind(m.id).execute(&e.seeder).await.unwrap();
    let (_, v) = fetch(&e, "/api/feed", &a).await;
    assert_eq!(titles(&v), ["chu de 2", "cau hoi 3"]);
    assert_eq!(
        fetch(&e, &format!("/api/feed/highlights?community_id={x}"), &a)
            .await
            .0,
        S::NOT_FOUND
    );
    sqlx::query("DELETE FROM user_sanctions")
        .execute(&e.seeder)
        .await
        .unwrap();
    sqlx::query("UPDATE communities SET status = 'archived' WHERE id = $1")
        .bind(x)
        .execute(&e.seeder)
        .await
        .unwrap();
    let (_, v) = fetch(&e, "/api/feed", &a).await;
    assert_eq!(titles(&v), ["chu de 2", "cau hoi 3"]);
    sqlx::query("UPDATE communities SET status = 'active' WHERE id = $1")
        .bind(x)
        .execute(&e.seeder)
        .await
        .unwrap();

    // Hết hiệu lực thành viên ⇒ mất ngay.
    sqlx::query("UPDATE memberships SET valid_to = now() - interval '1 minute' WHERE user_id = $1 AND community_id = $2")
        .bind(a.id).bind(y).execute(&e.seeder).await.unwrap();
    let (_, v) = fetch(&e, "/api/feed", &a).await;
    assert_eq!(titles(&v), ["cau hoi 1", "chu de 4"]);
}

#[tokio::test]
async fn highlights_count_only_public_content_of_my_communities() {
    let Some(e) = setup().await else {
        eprintln!("SKIPPED: env not set");
        return;
    };
    let (x, z) = (
        community(&e.seeder, "x").await,
        community(&e.seeder, "z").await,
    );
    let a = person(&e, "An", &[(x, "member", "full")]).await;
    let b = person(&e, "Binh", &[(x, "member", "full"), (z, "member", "full")]).await;
    let q = question(&e, x, &a, "co tra loi", "open", 5).await;
    question(&e, x, &a, "khong tra loi", "open", 5).await;
    question(&e, z, &b, "bi mat z", "open", 5).await;
    let hidden = question(&e, x, &a, "dang bi an", "hidden", 5).await;
    sqlx::query("UPDATE questions SET answer_count = 9")
        .execute(&e.seeder)
        .await
        .unwrap();
    sqlx::query("UPDATE questions SET answer_count = 0 WHERE title = 'khong tra loi'")
        .execute(&e.seeder)
        .await
        .unwrap();
    let tag = Uuid::now_v7();
    sqlx::query("INSERT INTO tags(id,community_id,slug,name) VALUES ($1,$2,'iso','ISO')")
        .bind(tag)
        .bind(x)
        .execute(&e.seeder)
        .await
        .unwrap();
    for i in [q, hidden] {
        sqlx::query("INSERT INTO question_tags(question_id,tag_id) VALUES ($1,$2)")
            .bind(i)
            .bind(tag)
            .execute(&e.seeder)
            .await
            .unwrap();
    }
    for (st, days) in [
        ("visible", 1),
        ("visible", 2),
        ("visible", 3),
        ("pending", 1),
        ("hidden", 1),
        ("visible", 40),
    ] {
        sqlx::query("INSERT INTO answers(id,question_id,community_id,author_id,body_md,body_html,status,created_at) VALUES ($1,$2,$3,$4,'tra loi','<p>x</p>',$5,now()-make_interval(days=>$6))")
            .bind(Uuid::now_v7()).bind(q).bind(x).bind(b.id).bind(st).bind(days).execute(&e.seeder).await.unwrap();
    }
    let (st, v) = fetch(&e, "/api/feed/highlights", &a).await;
    assert_eq!(st, S::OK);
    assert_eq!(
        v["hot"]
            .as_array()
            .unwrap()
            .iter()
            .map(|h| h["title"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["co tra loi"],
        "{v}"
    );
    assert_eq!(
        (
            v["tags"].as_array().unwrap().len(),
            &v["tags"][0]["questions"]
        ),
        (1, &1.into())
    );
    let c: Vec<_> = v["contributors"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["display_name"].as_str().unwrap(),
                c["contributions"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(c, [("Binh", 3), ("An", 2)]);
    // Tổng số: không cộng câu hỏi bị ẩn (answer_count = 9), chủ đề chờ duyệt, hay bất cứ thứ gì của cộng đồng z.
    topic(&e, x, &a, "chu de x", "open", 5).await;
    topic(&e, x, &a, "cho duyet", "pending", 5).await;
    topic(&e, z, &b, "bi mat z 2", "open", 5).await;
    let (_, v) = fetch(&e, "/api/feed/highlights", &a).await;
    assert_eq!(
        v["stats"],
        serde_json::json!({"questions": 2, "topics": 1, "replies": 9 + 2})
    );
}

#[tokio::test]
async fn feed_card_shows_my_vote_and_only_visible_last_reply() {
    let Some(e) = setup().await else {
        eprintln!("SKIPPED: env not set");
        return;
    };
    let x = community(&e.seeder, "x").await;
    let a = person(&e, "An", &[(x, "member", "full")]).await;
    let b = person(&e, "Binh", &[(x, "member", "full")]).await;
    let m = person(&e, "Mod", &[(x, "admin", "full")]).await;
    let q = question(&e, x, &a, "cau hoi", "open", 10).await;
    let t = topic(&e, x, &a, "chu de", "open", 20).await;
    let (_, v) = fetch(&e, "/api/feed", &b).await;
    assert_eq!(
        (&v["items"][0]["last_reply"], &v["items"][1]["last_reply"]),
        (&Value::Null, &Value::Null),
        "bài mở đầu không được tính là trả lời: {v}"
    );
    for (st, body, days) in [
        ("visible", "**tra loi** cu", 3),
        ("visible", "tra loi moi", 2),
        ("pending", "bi mat", 1),
        ("hidden", "bi mat", 0),
    ] {
        sqlx::query("INSERT INTO answers(id,question_id,community_id,author_id,body_md,body_html,status,created_at) VALUES ($1,$2,$3,$4,$5,'<p>x</p>',$6,now()-make_interval(days=>$7))")
            .bind(Uuid::now_v7()).bind(q).bind(x).bind(b.id).bind(body).bind(st).bind(days).execute(&e.seeder).await.unwrap();
    }
    for (n, st, body) in [
        (2, "visible", "bai hai"),
        (3, "pending", "bi mat"),
        (4, "removed", "bi mat"),
    ] {
        sqlx::query("INSERT INTO posts(id,topic_id,community_id,post_number,author_id,body_md,body_html,status) VALUES ($1,$2,$3,$4,$5,$6,'<p>x</p>',$7)")
            .bind(Uuid::now_v7()).bind(t).bind(x).bind(n).bind(b.id).bind(body).bind(st).execute(&e.seeder).await.unwrap();
    }
    let first: Uuid =
        sqlx::query_scalar("SELECT id FROM posts WHERE topic_id = $1 AND post_number = 1")
            .bind(t)
            .fetch_one(&e.seeder)
            .await
            .unwrap();
    sqlx::query(
        "INSERT INTO question_votes(user_id,question_id,value) VALUES ($1,$2,1),($3,$2,-1)",
    )
    .bind(b.id)
    .bind(q)
    .bind(m.id)
    .execute(&e.seeder)
    .await
    .unwrap();
    sqlx::query("INSERT INTO post_likes(user_id,post_id) VALUES ($1,$2)")
        .bind(b.id)
        .bind(first)
        .execute(&e.seeder)
        .await
        .unwrap();
    // Quản trị thấy được nội dung chờ duyệt ở nơi khác, nhưng bảng tin thì không.
    for (who, voted) in [(&b, true), (&m, false), (&a, false)] {
        let (_, v) = fetch(&e, "/api/feed", who).await;
        assert_eq!(v["items"][0]["last_reply"]["excerpt"], "tra loi moi", "{v}");
        assert_eq!(v["items"][0]["last_reply"]["author_name"], "Binh");
        assert_eq!(v["items"][1]["last_reply"]["excerpt"], "bai hai");
        assert_eq!(v["items"][1]["first_post_id"], first.to_string());
        assert_eq!(v["items"][0]["first_post_id"], Value::Null);
        assert_eq!(
            (&v["items"][0]["my_vote"], &v["items"][1]["my_vote"]),
            (&voted.into(), &voted.into())
        );
    }
}
