#![allow(clippy::unwrap_used, clippy::expect_used)]
//! T0: mọi thao tác ghi có giới hạn tần suất theo người dùng; tìm kiếm có cổng đồng thời (503 nhanh khi đầy).
mod common;
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use common::*;
use community_api::Limits;
use serde_json::Value;
use uuid::Uuid;

fn req(method: &str, uri: &str, cookie: Option<&str>) -> Request<Body> {
    let mut b = Request::builder()
        .method(method)
        .uri(uri)
        .header("origin", ORIGIN);
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    b.header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap()
}

fn tight(write: (i32, i32)) -> Limits {
    Limits {
        create_content: (1_000_000, 3600),
        login_ip: (1_000_000, 60),
        vote: (1_000_000, 60),
        chat: (1_000_000, 60),
        search: (1_000_000, 60),
        write,
        upload: (1000, 60),
    }
}

#[tokio::test]
async fn writes_are_limited_per_user_across_endpoints() {
    let Some(e) = setup_with(tight((3, 60))).await else {
        return;
    };
    let x = community(&e.seeder, "x").await;
    let a = person(&e, "A", &[(x, "member", "full")]).await;
    let b = person(&e, "B", &[(x, "member", "full")]).await;
    // 3 lần ghi (các endpoint KHÁC nhau) được qua; lần 4 bị 429 dù là endpoint khác.
    for uri in [
        "/api/notifications/read-all",
        "/api/notifications/read-all",
        "/api/notifications/read-all",
    ] {
        let (st, _, body) = send(&e.app, req("POST", uri, Some(&a.cookie))).await;
        assert_ne!(st, StatusCode::TOO_MANY_REQUESTS, "{body}");
    }
    let (st, h, body) = send(
        &e.app,
        req(
            "PUT",
            &format!("/api/questions/{}/vote", Uuid::now_v7()),
            Some(&a.cookie),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS, "{body}");
    assert!(body.contains("rate_limited"));
    assert!(h.get("cache-control").is_some());
    // Đọc không bị tính; người khác không bị ảnh hưởng; logout được miễn.
    for _ in 0..10 {
        let (st, _, _) = send(&e.app, req("GET", "/api/me", Some(&a.cookie))).await;
        assert_eq!(st, StatusCode::OK);
    }
    let (st, _, body) = send(
        &e.app,
        req("POST", "/api/notifications/read-all", Some(&b.cookie)),
    )
    .await;
    assert_ne!(st, StatusCode::TOO_MANY_REQUESTS, "{body}");
    let (st, _, _) = send(&e.app, req("POST", "/api/logout", Some(&a.cookie))).await;
    assert_ne!(st, StatusCode::TOO_MANY_REQUESTS);
    // Cookie rác không tạo bucket (không phình bảng rate_limits).
    let before: i64 = sqlx::query_scalar("SELECT count(*) FROM rate_limits")
        .fetch_one(&e.seeder)
        .await
        .unwrap();
    for i in 0..20 {
        let (st, _, _) = send(
            &e.app,
            req(
                "POST",
                "/api/notifications/read-all",
                Some(&format!("__Host-community_session=rac{i}")),
            ),
        )
        .await;
        assert_eq!(st, StatusCode::UNAUTHORIZED);
    }
    let after: i64 = sqlx::query_scalar("SELECT count(*) FROM rate_limits")
        .fetch_one(&e.seeder)
        .await
        .unwrap();
    assert_eq!(before, after, "cookie không hợp lệ không được sinh bucket");
}

/// Duyệt TOÀN BỘ route ghi từ openapi.json: mỗi route đều phải đi qua bộ giới hạn.
#[tokio::test]
async fn every_write_route_is_rate_limited() {
    let Some(e) = setup_with(tight((1, 60))).await else {
        return;
    };
    let x = community(&e.seeder, "x").await;
    let doc: Value = serde_json::from_str(include_str!("../../../openapi.json")).unwrap();
    let mut n = 0;
    for (path, item) in doc["paths"].as_object().unwrap() {
        for (method, op) in item.as_object().unwrap() {
            if matches!(method.as_str(), "get" | "head" | "options")
                || path.starts_with("/auth/")
                || path == "/api/logout"
                || op.get("security").is_none()
            {
                continue;
            }
            let mut p = path.clone();
            for prm in op["parameters"].as_array().cloned().unwrap_or_default() {
                if prm["in"] == "path" {
                    let name = prm["name"].as_str().unwrap();
                    let v = if prm["schema"]["type"] == "integer" {
                        "1".to_string()
                    } else if name == "kind" {
                        "question".into()
                    } else {
                        Uuid::now_v7().to_string()
                    };
                    p = p.replace(&format!("{{{name}}}"), &v);
                }
            }
            let u = person(&e, "U", &[(x, "member", "full")]).await;
            // Lần 1 dùng hết hạn mức (route nào cũng được); lần 2 vào route đang kiểm phải là 429.
            send(
                &e.app,
                req("POST", "/api/notifications/read-all", Some(&u.cookie)),
            )
            .await;
            let (st, _, body) =
                send(&e.app, req(&method.to_uppercase(), &p, Some(&u.cookie))).await;
            assert_eq!(
                st,
                StatusCode::TOO_MANY_REQUESTS,
                "{method} {p} không bị giới hạn: {body}"
            );
            n += 1;
        }
    }
    assert!(n >= 30, "số route ghi được kiểm: {n}");
}

#[tokio::test]
async fn search_gate_sheds_load_immediately_and_recovers() {
    let Some(e) = setup().await else { return };
    let x = community(&e.seeder, "x").await;
    let a = person(&e, "A", &[(x, "member", "full")]).await;
    let all = e.gate.clone().acquire_many_owned(8).await.unwrap();
    let t0 = std::time::Instant::now();
    for uri in [
        format!("/api/search?q=abc&c={x}"),
        format!("/api/communities/{x}/similar-questions?title=abcdef"),
    ] {
        let (st, _, body) = send(&e.app, get(&uri, Some(&a.cookie))).await;
        assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{uri}: {body}");
    }
    assert!(
        t0.elapsed() < std::time::Duration::from_millis(500),
        "phải từ chối ngay, không xếp hàng"
    );
    // Các endpoint khác không bị ảnh hưởng.
    let (st, _, _) = send(&e.app, get("/api/me", Some(&a.cookie))).await;
    assert_eq!(st, StatusCode::OK);
    // Yêu cầu bị từ chối vì quá tải KHÔNG được trừ hạn mức tìm kiếm của người dùng.
    let used: i64 =
        sqlx::query_scalar("SELECT count(*) FROM rate_limits WHERE bucket LIKE 'search:%'")
            .fetch_one(&e.seeder)
            .await
            .unwrap();
    assert_eq!(used, 0);
    drop(all);
    let (st, _, body) = send(
        &e.app,
        get(&format!("/api/search?q=abc&c={x}"), Some(&a.cookie)),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
}
