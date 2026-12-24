#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Ảnh bìa khóa học chép từ LMS (ADR-030). LMS ở đây là máy chủ HTTP thật trên 127.0.0.1, trả đúng những gì test đặt.
mod common;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Response, StatusCode, Uri, header},
};
use common::*;
use community_api::covers::Lms;
use http_body_util::BodyExt;
use serde_json::{Value, json};
use tower::ServiceExt;

const ONE: &[u8] = include_bytes!("../../../web/src/assets/covers/audit-team.webp");
const TWO: &[u8] = include_bytes!("../../../web/src/assets/covers/health-safety.webp");
const PNG: &[u8] = include_bytes!("../../../web/public/icon.png");
const DIR: &str = "0190a0b0-0000-7000-8000-000000000001";

fn file(n: u8, ext: &str) -> String {
    format!("{DIR}/0190a0b0-0000-7000-8000-0000000000{n:02}.{ext}")
}

#[derive(Default)]
struct Fake {
    list: Option<Value>,
    images: HashMap<String, Vec<u8>>,
    seen: Vec<(String, HeaderMap)>,
}
type Shared = Arc<Mutex<Fake>>;

/// Danh sách None thì 500; ảnh có nội dung "redirect:<địa chỉ>" thì 302 tới đó.
async fn start() -> (Shared, Lms) {
    let fake: Shared = Default::default();
    let s = fake.clone();
    let app = Router::new().fallback(move |uri: Uri, h: HeaderMap| {
        let s = s.clone();
        async move {
            let mut f = s.lock().unwrap();
            f.seen.push((uri.to_string(), h));
            let out = |st, b: Vec<u8>| Response::builder().status(st).body(Body::from(b)).unwrap();
            let moved = |to: &str| {
                Response::builder()
                    .status(302)
                    .header(header::LOCATION, to)
                    .body(Body::empty())
                    .unwrap()
            };
            if uri.path() == "/api/v1/pages/courses" {
                return match &f.list {
                    None => out(StatusCode::INTERNAL_SERVER_ERROR, vec![]),
                    Some(v) => out(StatusCode::OK, v.to_string().into_bytes()),
                };
            }
            let p = uri
                .path()
                .strip_prefix("/storage/public/course-thumbnails/");
            match p.and_then(|p| f.images.get(p)) {
                Some(b) if b.starts_with(b"redirect:") => {
                    moved(std::str::from_utf8(&b[9..]).unwrap())
                }
                Some(b) => out(StatusCode::OK, b.clone()),
                None => out(StatusCode::NOT_FOUND, vec![]),
            }
        }
    });
    let l = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let lms = Lms::new(&format!("http://{}", l.local_addr().unwrap())).unwrap();
    tokio::spawn(axum::serve(l, app).into_future());
    (fake, lms)
}

fn publish(f: &Shared, courses: &[(&str, Value)]) {
    let list: Vec<_> = courses
        .iter()
        .map(|(id, t)| json!({"id": id, "thumbnail_path": t}))
        .collect();
    f.lock().unwrap().list = Some(json!({ "published": list }));
}
fn image(f: &Shared, path: &str, bytes: &[u8]) {
    f.lock().unwrap().images.insert(path.into(), bytes.into());
}

/// Địa chỉ ảnh bìa mà người xem nhận được, theo slug.
async fn url(e: &Env, p: &Person, slug: &str) -> Option<String> {
    let (st, _, b) = send(&e.app, get("/api/communities", Some(&p.cookie))).await;
    assert_eq!(st, StatusCode::OK, "{b}");
    let v: Vec<Value> = serde_json::from_str(&b).unwrap();
    let c = v.iter().find(|c| c["slug"] == slug).unwrap();
    assert!(c.as_object().unwrap().contains_key("cover_url"));
    c["cover_url"].as_str().map(Into::into)
}
async fn bytes(e: &Env, p: &Person, url: &str) -> (HeaderMap, Vec<u8>) {
    let r = e.app.clone().oneshot(get(url, Some(&p.cookie))).await;
    let r = r.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let h = r.headers().clone();
    (h, r.into_body().collect().await.unwrap().to_bytes().into())
}

#[tokio::test]
async fn cover_follows_the_lms_and_survives_its_failures() {
    let Some(e) = setup().await else { return };
    let (lms, client) = start().await;
    let (a, b) = (
        community(&e.seeder, "khoa-a").await,
        community(&e.seeder, "khoa-b").await,
    );
    let p = person(&e, "Lan", &[(a, "member", "full"), (b, "member", "full")]).await;
    let sync = async || client.sync(e.db.pool(), &e.state.uploads).await;

    // LMS hỏng ngay từ đầu: chỉ là chưa có ảnh.
    assert!(sync().await.is_err());
    assert_eq!(url(&e, &p, "khoa-a").await, None);

    image(&lms, &file(1, "webp"), ONE);
    publish(
        &lms,
        &[("khoa-a", json!(file(1, "webp"))), ("khoa-b", Value::Null)],
    );
    let r = sync().await.unwrap();
    assert_eq!((r.saved, r.removed, r.failed), (1, 0, 0));
    let first = url(&e, &p, "khoa-a").await.unwrap();
    assert_eq!(url(&e, &p, "khoa-b").await, None);
    let (h, got) = bytes(&e, &p, &first).await;
    assert_eq!(got, ONE);
    assert_eq!(h[header::CONTENT_TYPE], "image/webp");
    assert_eq!(
        h[header::CACHE_CONTROL],
        "private, max-age=31536000, immutable"
    );
    assert_eq!(h["x-content-type-options"], "nosniff");
    // Một cộng đồng (GET theo id) trả cùng địa chỉ.
    let (_, _, one) = send(
        &e.app,
        get(&format!("/api/communities/{a}"), Some(&p.cookie)),
    )
    .await;
    assert!(one.contains(&first));
    assert_eq!(send(&e.app, get(&first, None)).await.0, 401);
    let (st, ..) = send(&e.app, get("/api/covers/khong-co", Some(&p.cookie))).await;
    assert_eq!(st, StatusCode::NOT_FOUND);

    // Không đổi gì ⇒ không ghi gì.
    assert_eq!(sync().await.unwrap().saved, 0);

    // Đổi đường dẫn, rồi thay ruột tệp ở cùng đường dẫn: cả hai đều đổi địa chỉ ảnh.
    image(&lms, &file(2, "png"), PNG);
    publish(&lms, &[("khoa-a", json!(file(2, "png")))]);
    assert_eq!(sync().await.unwrap().saved, 1);
    let second = url(&e, &p, "khoa-a").await.unwrap();
    assert_ne!(first, second);
    let (h, got) = bytes(&e, &p, &second).await;
    assert_eq!(
        (got.as_slice(), &h[header::CONTENT_TYPE]),
        (PNG, &"image/png".parse().unwrap())
    );
    image(&lms, &file(2, "png"), TWO);
    assert_eq!(sync().await.unwrap().saved, 1);
    let third = url(&e, &p, "khoa-a").await.unwrap();
    assert_ne!(second, third);

    // Giữ ảnh khi: khóa ngừng phát hành, LMS lỗi, thiếu trường, danh sách lạ.
    publish(&lms, &[]);
    sync().await.unwrap();
    assert_eq!(url(&e, &p, "khoa-a").await.as_ref(), Some(&third));
    for list in [
        None,
        Some(json!({"published": null})),
        Some(json!([])),
        Some(json!({"error": "x"})),
    ] {
        lms.lock().unwrap().list = list;
        assert!(sync().await.is_err());
        assert_eq!(url(&e, &p, "khoa-a").await.as_ref(), Some(&third));
    }
    lms.lock().unwrap().list = Some(json!({"published": [{"id": "khoa-a"}, {"x": 1}, 7]}));
    assert_eq!(sync().await.unwrap().failed, 3);
    assert_eq!(url(&e, &p, "khoa-a").await.as_ref(), Some(&third));

    // Còn phát hành mà bị gỡ ảnh ⇒ về ảnh dự phòng.
    publish(&lms, &[("khoa-a", Value::Null)]);
    assert_eq!(sync().await.unwrap().removed, 1);
    assert_eq!(url(&e, &p, "khoa-a").await, None);
    publish(&lms, &[("khoa-a", json!(""))]);
    assert_eq!(sync().await.unwrap().failed, 0);

    // Không cookie, không thông tin người dùng nào đi sang LMS.
    for (uri, h) in &lms.lock().unwrap().seen {
        let mut names: Vec<_> = h.keys().map(|k| k.as_str()).collect();
        names.sort_unstable();
        assert_eq!(names, ["host"], "{uri}");
    }
}

#[tokio::test]
async fn bad_images_never_replace_a_good_one() {
    let Some(e) = setup().await else { return };
    let (lms, client) = start().await;
    let a = community(&e.seeder, "khoa-a").await;
    let p = person(&e, "Lan", &[(a, "member", "full")]).await;
    let sync = async || client.sync(e.db.pool(), &e.state.uploads).await.unwrap();
    image(&lms, &file(1, "webp"), ONE);
    publish(&lms, &[("khoa-a", json!(file(1, "webp")))]);
    sync().await;
    let good = url(&e, &p, "khoa-a").await;
    assert!(good.is_some());

    // Đích chuyển hướng là một ảnh hợp lệ khác: đi theo thì sẽ lưu được, nên phải thấy là không đi.
    image(&lms, &file(4, "webp"), TWO);
    let away = format!(
        "redirect:/storage/public/course-thumbnails/{}",
        file(4, "webp")
    );
    let mut big = ONE.to_vec();
    big.resize(4 * 1024 * 1024 + 1, 0);
    let mut cut = ONE.to_vec();
    cut.truncate(200);
    for (what, data) in [
        ("SVG", b"<svg xmlns='http://www.w3.org/2000/svg'/>".to_vec()),
        ("HTML", b"<!doctype html><script>1</script>".to_vec()),
        ("GIF", b"GIF89a\x01\x00\x01\x00".to_vec()),
        ("rỗng", vec![]),
        ("quá 4 MB", big),
        ("cụt", cut),
        ("chuyển hướng", away.into_bytes()),
    ] {
        image(&lms, &file(3, "webp"), &data);
        publish(&lms, &[("khoa-a", json!(file(3, "webp")))]);
        let r = sync().await;
        assert_eq!((r.saved, r.removed, r.failed), (0, 0, 1), "{what}");
        assert_eq!(url(&e, &p, "khoa-a").await, good, "{what}");
    }

    // Đường dẫn lạ: không gọi LMS lần nào ngoài danh sách.
    lms.lock().unwrap().seen.clear();
    for path in [
        "../../api/v1/me",
        "http://127.0.0.1:1/x.webp",
        "x.webp",
        "%2e%2e/a.webp",
    ] {
        publish(&lms, &[("khoa-a", json!(path))]);
        assert_eq!(sync().await.failed, 1);
    }
    assert!(
        lms.lock()
            .unwrap()
            .seen
            .iter()
            .all(|s| s.0 == "/api/v1/pages/courses")
    );
    assert_eq!(url(&e, &p, "khoa-a").await, good);
}

/// "Cộng đồng chung" và tổ chức không lấy ảnh khóa học dù trùng mã.
#[tokio::test]
async fn only_course_communities_have_covers() {
    let Some(e) = setup().await else { return };
    let (lms, client) = start().await;
    let a = community(&e.seeder, "trung-ma").await;
    let p = person(&e, "Lan", &[(a, "member", "full")]).await;
    sqlx::query("UPDATE communities SET kind = 'organization' WHERE id = $1")
        .bind(a)
        .execute(&e.seeder)
        .await
        .unwrap();
    image(&lms, &file(1, "webp"), ONE);
    publish(&lms, &[("trung-ma", json!(file(1, "webp")))]);
    let r = client.sync(e.db.pool(), &e.state.uploads).await.unwrap();
    assert_eq!(r.saved, 1);
    assert_eq!(url(&e, &p, "trung-ma").await, None);
    assert_eq!(url(&e, &p, "global").await, None);
}
