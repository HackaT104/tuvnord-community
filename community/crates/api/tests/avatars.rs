#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Ảnh đại diện lưu trên máy chủ và số thành viên thật.
mod common;
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use common::*;
use serde_json::{Value, json};
use uuid::Uuid;

fn put(cookie: &str, body: Value) -> Request<Body> {
    Request::builder()
        .method("PUT")
        .uri("/api/me/avatar")
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, cookie)
        .header("origin", ORIGIN)
        .body(Body::from(body.to_string()))
        .unwrap()
}

/// Các (người, ảnh) mà `viewer` thấy trong `ids`.
async fn seen(e: &Env, viewer: &Person, ids: &[Uuid]) -> Vec<(Uuid, i64)> {
    let q = ids
        .iter()
        .map(Uuid::to_string)
        .collect::<Vec<_>>()
        .join(",");
    let (st, _, b) = send(
        &e.app,
        get(&format!("/api/avatars?ids={q}"), Some(&viewer.cookie)),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{b}");
    let mut v: Vec<_> = serde_json::from_str::<Vec<Value>>(&b)
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["user_id"].as_str().unwrap().parse().unwrap(),
                r["avatar"].as_i64().unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

/// Cộng đồng chung (mọi người đều vào) làm ai cũng thấy ai; bỏ đi để thử ranh giới.
async fn leave_global(e: &Env) {
    sqlx::query("DELETE FROM memberships WHERE community_id IN (SELECT id FROM communities WHERE kind='global')")
        .execute(&e.seeder)
        .await
        .unwrap();
}

#[tokio::test]
async fn avatar_is_saved_validated_and_visible_only_to_shared_communities() {
    let Some(e) = setup().await else { return };
    let x = community(&e.seeder, "x").await;
    let y = community(&e.seeder, "y").await;
    let a = person(&e, "A", &[(x, "member", "full")]).await;
    let b = person(&e, "B", &[(x, "member", "readonly")]).await;
    let c = person(&e, "C", &[(y, "member", "full")]).await;
    leave_global(&e).await;
    let all = [a.id, b.id, c.id];

    assert_eq!(seen(&e, &a, &all).await, vec![], "chưa ai chọn ảnh");
    for (p, n) in [(&a, 7), (&b, 24), (&c, 1)] {
        let (st, _, body) = send(&e.app, put(&p.cookie, json!({"avatar": n}))).await;
        assert_eq!(st, StatusCode::OK, "{body}");
    }
    let sorted = |mut v: Vec<(Uuid, i64)>| {
        v.sort();
        v
    };
    assert_eq!(
        seen(&e, &a, &all).await,
        sorted(vec![(a.id, 7), (b.id, 24)])
    );
    assert_eq!(seen(&e, &c, &all).await, vec![(c.id, 1)]);

    // Giá trị sai hoặc thiếu trường không làm mất ảnh đang có.
    for bad in [
        json!({"avatar": 0}),
        json!({"avatar": 25}),
        json!({"avatar": "7"}),
        json!({}),
    ] {
        let (st, _, _) = send(&e.app, put(&a.cookie, bad.clone())).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{bad}");
    }
    assert_eq!(seen(&e, &b, &[a.id]).await, vec![(a.id, 7)]);

    // Người đã rời: bài cũ còn hiện nên ảnh cũng còn; nhưng chính họ thôi thấy người khác.
    sqlx::query("UPDATE memberships SET valid_to = now() - interval '1 day' WHERE user_id = $1")
        .bind(b.id)
        .execute(&e.seeder)
        .await
        .unwrap();
    assert_eq!(seen(&e, &a, &[b.id]).await, vec![(b.id, 24)]);
    assert_eq!(seen(&e, &b, &all).await, vec![(b.id, 24)]);

    let (st, _, _) = send(&e.app, put(&a.cookie, json!({"avatar": null}))).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(seen(&e, &a, &[a.id]).await, vec![]);
}

#[tokio::test]
async fn avatar_list_rejects_bad_and_oversized_queries() {
    let Some(e) = setup().await else { return };
    let a = person(&e, "A", &[]).await;
    let many = vec![Uuid::nil().to_string(); 51].join(",");
    for q in ["", "abc", &many] {
        let (st, _, _) = send(
            &e.app,
            get(&format!("/api/avatars?ids={q}"), Some(&a.cookie)),
        )
        .await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{q}");
    }
}

#[tokio::test]
async fn avatar_survives_lms_sync() {
    let Some(e) = setup().await else { return };
    let mut id = ident(true);
    let cookie = login_ok(&e, id.clone()).await;
    send(&e.app, put(&cookie, json!({"avatar": 5}))).await;
    id.display_name = "Tên mới từ LMS".into();
    login_ok(&e, id.clone()).await;
    let row: (String, Option<i16>) =
        sqlx::query_as("SELECT display_name, avatar FROM users WHERE lms_user_id = $1")
            .bind(id.lms_user_id)
            .fetch_one(&e.seeder)
            .await
            .unwrap();
    assert_eq!(row, ("Tên mới từ LMS".into(), Some(5)));
}

#[tokio::test]
async fn member_count_skips_expired_and_locked_people() {
    let Some(e) = setup().await else { return };
    let x = community(&e.seeder, "x").await;
    let a = person(&e, "A", &[(x, "member", "full")]).await;
    let _readonly = person(&e, "B", &[(x, "member", "readonly")]).await;
    let gone = person(&e, "C", &[(x, "member", "full")]).await;
    let locked = person(&e, "D", &[(x, "member", "full")]).await;
    let count = async || {
        let (_, _, one) = send(
            &e.app,
            get(&format!("/api/communities/{x}"), Some(&a.cookie)),
        )
        .await;
        let (_, _, list) = send(&e.app, get("/api/communities", Some(&a.cookie))).await;
        let one: Value = serde_json::from_str(&one).unwrap();
        let list: Vec<Value> = serde_json::from_str(&list).unwrap();
        let in_list = list.iter().find(|c| c["id"] == json!(x)).unwrap();
        assert_eq!(one["member_count"], in_list["member_count"]);
        one["member_count"].as_i64().unwrap()
    };
    assert_eq!(count().await, 4);
    sqlx::query("UPDATE memberships SET valid_to = now() - interval '1 day' WHERE user_id = $1")
        .bind(gone.id)
        .execute(&e.seeder)
        .await
        .unwrap();
    sqlx::query("UPDATE users SET status = 'lms_disabled' WHERE id = $1")
        .bind(locked.id)
        .execute(&e.seeder)
        .await
        .unwrap();
    assert_eq!(count().await, 2);
}
