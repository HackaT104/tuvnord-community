#![allow(clippy::unwrap_used, clippy::expect_used)]
//! S9: kiểm tra bảo mật THEO DANH MỤC ROUTE (đọc từ openapi.json): không route nào cần phiên mà lại chạy được khi thiếu phiên;
//! không route ghi nào chấp nhận Origin sai/thiếu; lỗi không lộ chi tiết nội bộ; header an toàn trên phản hồi.
mod common;
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use common::*;
use serde_json::Value;
use uuid::Uuid;

const OPENAPI: &str = include_str!("../../../openapi.json");

/// (method, path đã thay tham số, có cần phiên, có thể ghi)
fn operations() -> Vec<(String, String, bool, bool)> {
    let doc: Value = serde_json::from_str(OPENAPI).unwrap();
    let mut out = vec![];
    for (path, item) in doc["paths"].as_object().unwrap() {
        for (method, op) in item.as_object().unwrap() {
            let mut p = path.clone();
            let mut query = vec![];
            for prm in op["parameters"].as_array().cloned().unwrap_or_default() {
                let name = prm["name"].as_str().unwrap();
                let ty = prm["schema"]["type"].as_str().unwrap_or("string");
                let val = match (ty, prm["schema"]["format"].as_str(), name) {
                    ("integer", _, _) => "1".to_string(),
                    (_, Some("uuid"), _) => Uuid::now_v7().to_string(),
                    (_, _, "kind") => "question".to_string(),
                    _ => "x".to_string(),
                };
                if prm["in"] == "path" {
                    p = p.replace(&format!("{{{name}}}"), &val);
                } else if prm["required"] == true {
                    query.push(format!("{name}={val}"));
                }
            }
            if !query.is_empty() {
                p = format!("{p}?{}", query.join("&"));
            }
            let needs_session = op.get("security").is_some();
            let writes = !matches!(method.as_str(), "get" | "head" | "options");
            out.push((method.to_uppercase(), p, needs_session, writes));
        }
    }
    out
}

fn req(method: &str, uri: &str, cookie: Option<&str>, origin: Option<&str>) -> Request<Body> {
    let mut b = Request::builder().method(method).uri(uri);
    if let Some(c) = cookie {
        b = b.header(header::COOKIE, c);
    }
    if let Some(o) = origin {
        b = b.header("origin", o);
    }
    b.header(header::CONTENT_TYPE, "application/json")
        .body(Body::from("{}"))
        .unwrap()
}

#[tokio::test]
async fn every_session_route_rejects_anonymous_callers() {
    let Some(e) = setup().await else { return };
    let ops = operations();
    assert!(ops.len() >= 60, "danh mục route đọc được: {}", ops.len());
    let mut strict401 = 0;
    for (m, p, needs, _) in &ops {
        if !needs {
            continue;
        }
        // Có Origin đúng (để không bị chặn bởi origin_check) nhưng KHÔNG có cookie phiên.
        let (st, _, body) = send(&e.app, req(m, p, None, Some(ORIGIN))).await;
        assert_eq!(
            st,
            StatusCode::UNAUTHORIZED,
            "{m} {p} ⇒ {st} khi không có phiên: {body}"
        );
        strict401 += 1;
    }
    let total = ops.iter().filter(|o| o.2).count();
    assert_eq!(strict401, total);
    eprintln!("anonymous: {strict401}/{total} route đều 401, kể cả khi body/query sai");
}

#[tokio::test]
async fn every_write_route_requires_exact_origin() {
    let Some(e) = setup().await else { return };
    let x = community(&e.seeder, "x").await;
    let a = person(&e, "An", &[(x, "admin", "full")]).await;
    let mut n = 0;
    for (m, p, _, writes) in operations() {
        if !writes || p.starts_with("/auth/") {
            continue;
        }
        for origin in [
            None,
            Some("https://evil.example"),
            Some("https://community.test.evil.example"),
            Some("null"),
            Some("https://community.test/"),
        ] {
            let (st, _, body) = send(&e.app, req(&m, &p, Some(&a.cookie), origin)).await;
            assert_eq!(
                st,
                StatusCode::FORBIDDEN,
                "{m} {p} Origin={origin:?} phải bị từ chối: {body}"
            );
            assert!(body.contains("bad_origin"), "{body}");
        }
        n += 1;
    }
    assert!(n >= 25, "số route ghi được kiểm: {n}");
    eprintln!("origin: {n} route ghi × 5 Origin sai đều 403");
}

#[tokio::test]
async fn errors_do_not_leak_internals_and_responses_carry_request_id() {
    let Some(e) = setup().await else { return };
    let x = community(&e.seeder, "x").await;
    let a = person(&e, "An", &[(x, "member", "full")]).await;
    // Id không tồn tại, id sai định dạng, JSON hỏng, tham số lạ: không được có 500 và không có chuỗi nội bộ (SQL, đường dẫn, tên bảng).
    let cases: Vec<(&str, String, &str)> = vec![
        ("GET", format!("/api/questions/{}", Uuid::now_v7()), ""),
        (
            "GET",
            "/api/questions/kh%C3%B4ng-ph%E1%BA%A3i-uuid".into(),
            "",
        ),
        (
            "GET",
            "/api/communities/%27%3B%20DROP%20TABLE%20questions%3B--/questions".into(),
            "",
        ),
        (
            "POST",
            format!("/api/communities/{x}/questions"),
            "{không phải json",
        ),
        (
            "POST",
            format!("/api/communities/{x}/questions"),
            "{\"title\":123}",
        ),
        (
            "GET",
            format!("/api/communities/{x}/questions?cursor=%00%ff&limit=-5"),
            "",
        ),
        ("GET", "/api/search?q=%27%29%3B%20SELECT%201--".into(), ""),
        ("GET", format!("/api/search?q={}", "a".repeat(5000)), ""),
    ];
    for (m, uri, body) in cases {
        let r = Request::builder()
            .method(m)
            .uri(&uri)
            .header(header::COOKIE, &a.cookie)
            .header("origin", ORIGIN)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        let (st, h, text) = send(&e.app, r).await;
        assert!(!st.is_server_error(), "{m} {uri} ⇒ {st}: {text}");
        let low = text.to_lowercase();
        for bad in [
            "sqlx",
            "postgres",
            "select ",
            "syntax error",
            "/home/",
            "panicked",
            "stack",
            "relation \"",
        ] {
            assert!(!low.contains(bad), "{m} {uri} rò rỉ '{bad}': {text}");
        }
        assert!(h.get("x-request-id").is_some(), "{uri} thiếu x-request-id");
    }
}

#[tokio::test]
async fn session_cookie_is_hardened_and_token_is_not_stored_raw() {
    let Some(e) = setup().await else { return };
    let cookie = login_ok(&e, ident(true)).await;
    let raw = cookie.split_once('=').unwrap().1.to_string();
    // Cookie ở dạng `__Host-…` (bắt buộc Secure, Path=/, không Domain) — thuộc tính kiểm ở sso_flow; ở đây kiểm DB.
    assert!(cookie.starts_with("__Host-"), "{cookie}");
    let n: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sessions WHERE id_hash = convert_to($1, 'UTF8')")
            .bind(&raw)
            .fetch_one(&e.seeder)
            .await
            .unwrap();
    assert_eq!(n, 0, "token thô không được nằm trong DB");
    let len: i32 = sqlx::query_scalar("SELECT octet_length(id_hash) FROM sessions LIMIT 1")
        .fetch_one(&e.seeder)
        .await
        .unwrap();
    assert_eq!(len, 32, "chỉ lưu SHA-256");
    assert!(
        raw.len() >= 43,
        "token ≥ 256 bit (base64url): {}",
        raw.len()
    );
}

#[tokio::test]
async fn api_responses_are_not_cacheable_and_not_sniffable() {
    let Some(e) = setup().await else { return };
    let x = community(&e.seeder, "x").await;
    let a = person(&e, "An", &[(x, "member", "full")]).await;
    for (m, uri, cookie, origin) in [
        ("GET", "/api/me".to_string(), Some(a.cookie.as_str()), None),
        ("GET", "/api/me".to_string(), None, None),
        (
            "GET",
            format!("/api/communities/{x}/questions"),
            Some(a.cookie.as_str()),
            None,
        ),
        (
            "GET",
            format!("/api/questions/{}", Uuid::now_v7()),
            Some(a.cookie.as_str()),
            None,
        ),
        (
            "POST",
            "/api/logout".to_string(),
            Some(a.cookie.as_str()),
            Some(ORIGIN),
        ),
        (
            "POST",
            format!("/api/communities/{x}/questions"),
            Some(a.cookie.as_str()),
            Some("https://evil.example"),
        ),
        ("GET", "/auth/login".to_string(), None, None),
        ("GET", "/auth/lms".to_string(), None, None),
        ("GET", "/healthz".to_string(), None, None),
    ] {
        let (st, h, _) = send(&e.app, req(m, &uri, cookie, origin)).await;
        if uri == "/auth/lms" {
            assert_eq!(st, StatusCode::SEE_OTHER);
            assert_eq!(h[header::LOCATION], "https://lms.test/");
        }
        assert_eq!(
            h.get("x-content-type-options").map(|v| v.to_str().unwrap()),
            Some("nosniff"),
            "{m} {uri} ({st})"
        );
        assert_eq!(
            h.get("referrer-policy").map(|v| v.to_str().unwrap()),
            Some("no-referrer"),
            "{m} {uri}"
        );
        if uri.starts_with("/api/") || uri.starts_with("/auth/") {
            assert_eq!(
                h.get("cache-control").map(|v| v.to_str().unwrap()),
                Some("no-store"),
                "{m} {uri} ({st})"
            );
        }
    }
}
