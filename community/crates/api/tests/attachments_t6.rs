#![allow(clippy::unwrap_used, clippy::expect_used)]
//! T6: tải lên, quyền tải về theo nội dung, hạn mức, gỡ/khôi phục và dọn tệp.
mod common;

use axum::{
    Router,
    body::Body,
    http::{HeaderMap, Method, Request, StatusCode, header},
};
use common::*;
use community_api::attachments::{Store, Uploads, sweep, sweep_strays};
use http_body_util::BodyExt;
use serde_json::{Value, json};
use std::{path::PathBuf, sync::Arc, time::Duration};
use tower::ServiceExt;
use uuid::Uuid;

struct Box_ {
    e: Env,
    app: Router,
    dir: PathBuf,
    store: Arc<Store>,
}

async fn start(quota: Option<i64>, max_total: u64) -> Option<Box_> {
    let e = setup().await?;
    let dir = std::env::temp_dir().join(format!("att_{}", Uuid::now_v7().simple()));
    let mut uploads = Uploads::open(dir.clone(), max_total).await.unwrap();
    if let Some(q) = quota {
        uploads.quota = q;
        // Test hạn mức cần nhiều lượt chạy thật sự cùng lúc.
        uploads.per_user = community_api::ratelimit::PerKey::new(100);
    }
    let store = uploads.store.clone().unwrap();
    let mut state = e.state.clone();
    state.uploads = uploads;
    Some(Box_ {
        app: community_api::router(state),
        e,
        dir,
        store,
    })
}

impl Drop for Box_ {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn on_disk(dir: &PathBuf) -> usize {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|d| std::fs::read_dir(d.unwrap().path()).unwrap().count())
        .sum()
}

/// PDF giả nặng đúng `n` byte (được lưu nguyên nên tính được hạn mức).
fn pdf(n: usize) -> Vec<u8> {
    let mut b = b"%PDF-1.7\n".to_vec();
    b.resize(n - 6, b' ');
    b.extend(b"%%EOF\n");
    b
}

fn up(c: Uuid, name: &str, who: Option<&str>, data: Vec<u8>) -> Request<Body> {
    let mut b = Request::post(format!("/api/communities/{c}/attachments?name={name}"))
        .header("origin", ORIGIN)
        .header(header::CONTENT_LENGTH, data.len());
    if let Some(k) = who {
        b = b.header(header::COOKIE, k);
    }
    b.body(Body::from(data)).unwrap()
}

async fn put_pending(b: &Box_, c: Uuid, p: &Person) -> Uuid {
    let (st, _, t) = send(&b.app, up(c, "tai-lieu.pdf", Some(&p.cookie), pdf(500))).await;
    assert_eq!(st, StatusCode::CREATED, "{t}");
    assert!(t.contains(r#""scan":"pending""#), "{t}");
    id_of(&t)
}

async fn set_scan(b: &Box_, id: Uuid, scan: &str) {
    sqlx::query("UPDATE attachments SET scan = $2 WHERE id = $1")
        .bind(id)
        .bind(scan)
        .execute(&b.e.seeder)
        .await
        .unwrap();
}

/// Đã qua trình quét (trình quét thật có test riêng ở crates/scan).
async fn put(b: &Box_, c: Uuid, p: &Person) -> Uuid {
    let id = put_pending(b, c, p).await;
    set_scan(b, id, "clean").await;
    id
}

async fn dl(b: &Box_, id: Uuid, p: &Person) -> StatusCode {
    send(
        &b.app,
        get(&format!("/api/attachments/{id}"), Some(&p.cookie)),
    )
    .await
    .0
}

async fn write(b: &Box_, m: Method, uri: &str, p: &Person, body: Value) -> (StatusCode, String) {
    let mut r = post(uri, Some(&p.cookie), None, body, Some(ORIGIN));
    *r.method_mut() = m;
    let (st, _, t) = send(&b.app, r).await;
    (st, t)
}

fn link(id: Uuid) -> String {
    format!("Nội dung kèm tệp [x](attachment:{id})")
}

#[tokio::test]
async fn upload_checks_identity_permission_type_and_size() {
    let Some(b) = start(None, 1 << 30).await else {
        return;
    };
    let c = community(&b.e.seeder, "a").await;
    let m = person(&b.e, "M", &[(c, "member", "full")]).await;
    let ro = person(&b.e, "RO", &[(c, "member", "readonly")]).await;
    let out = person(&b.e, "Out", &[]).await;
    let go = async |r| send(&b.app, r).await;

    assert_eq!(
        go(up(c, "a.pdf", None, pdf(99))).await.0,
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        go(up(c, "a.pdf", Some(&out.cookie), pdf(99))).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        go(up(c, "a.pdf", Some(&ro.cookie), pdf(99))).await.0,
        StatusCode::FORBIDDEN
    );
    let mut evil = up(c, "a.pdf", Some(&m.cookie), pdf(99));
    evil.headers_mut()
        .insert("origin", "https://evil.example".parse().unwrap());
    assert_eq!(go(evil).await.0, StatusCode::FORBIDDEN);

    let svg = b"<svg onload='alert(1)'/>".to_vec();
    for (name, data) in [("a.svg", svg.clone()), ("a.png", svg), ("a.png", pdf(99))] {
        let (st, _, t) = go(up(c, name, Some(&m.cookie), data)).await;
        assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY, "{t}");
    }
    let big = pdf(5 * 1024 * 1024 + 1);
    assert_eq!(
        go(up(c, "a.pdf", Some(&m.cookie), big.clone())).await.0,
        StatusCode::PAYLOAD_TOO_LARGE
    );
    // Không khai Content-Length: vẫn bị chặn khi đọc quá trần.
    let mut r = up(c, "a.pdf", Some(&m.cookie), big);
    r.headers_mut().remove(header::CONTENT_LENGTH);
    assert_eq!(go(r).await.0, StatusCode::PAYLOAD_TOO_LARGE);
    assert_eq!(on_disk(&b.dir), 0, "bị từ chối thì không để lại tệp");

    // Tên có đường dẫn chỉ còn phần tên; tệp trên đĩa mang id.
    let (st, _, t) = go(up(
        c,
        "..%2F..%2Fetc%2Fpasswd.pdf",
        Some(&m.cookie),
        pdf(99),
    ))
    .await;
    assert_eq!(st, StatusCode::CREATED, "{t}");
    let v: Value = serde_json::from_str(&t).unwrap();
    assert_eq!(
        (&v["name"], &v["kind"], &v["size_bytes"]),
        (&json!("passwd.pdf"), &json!("pdf"), &json!(99))
    );
    assert!(b.store.path(id_of(&t)).is_file() && on_disk(&b.dir) == 1);
    // Hạn 1 MB của các route khác không đổi.
    let (st, _) = write(
        &b,
        Method::POST,
        &format!("/api/communities/{c}/questions"),
        &m,
        json!({"title": "Câu hỏi dài", "body_md": "x".repeat(1_100_000)}),
    )
    .await;
    assert_eq!(st, StatusCode::PAYLOAD_TOO_LARGE);
    // Chưa cấu hình thư mục ⇒ 503.
    assert_eq!(
        send(&b.e.app, up(c, "a.pdf", Some(&m.cookie), pdf(99)))
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
}

#[tokio::test]
async fn image_roundtrip_headers_and_revalidation() {
    let Some(b) = start(None, 1 << 30).await else {
        return;
    };
    let c = community(&b.e.seeder, "a").await;
    let m = person(&b.e, "M", &[(c, "member", "full")]).await;
    let n = person(&b.e, "N", &[(c, "member", "full")]).await;
    // GIF 1×1 hợp lệ.
    let gif =
        b"GIF89a\x01\0\x01\0\x80\0\0\xff\xff\xff\0\0\0,\0\0\0\0\x01\0\x01\0\0\x02\x02D\x01\0;"
            .to_vec();
    let (st, _, t) = send(
        &b.app,
        up(c, "%E1%BA%A3nh%22%0D%0Ax.gif", Some(&m.cookie), gif),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{t}");
    let id = id_of(&t);
    let (st, _, q) = ask(
        &b.app,
        &m,
        c,
        "Câu hỏi có ảnh",
        &format!("Xem ![Sơ đồ](attachment:{id})"),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{q}");
    let html = serde_json::from_str::<Value>(&q).unwrap()["body_html"]
        .as_str()
        .unwrap()
        .to_string();
    assert!(
        html.contains(&format!("src=\"/api/attachments/{id}\"")) && html.contains("alt=\"Sơ đồ\""),
        "{html}"
    );

    let uri = format!("/api/attachments/{id}");
    let r = b
        .app
        .clone()
        .oneshot(get(&uri, Some(&n.cookie)))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let h: HeaderMap = r.headers().clone();
    let is = |k: &str, v: &str| assert_eq!(h[k].to_str().unwrap(), v, "{k}");
    is("content-type", "image/gif");
    is("x-content-type-options", "nosniff");
    is("cache-control", "private, no-cache");
    is("content-security-policy", "default-src 'none'; sandbox");
    is("cross-origin-resource-policy", "same-origin");
    is(
        "content-disposition",
        "inline; filename=\"_nh_x.gif\"; filename*=UTF-8''%E1%BA%A3nh%22x.gif",
    );
    let body = r.into_body().collect().await.unwrap().to_bytes();
    assert_eq!(
        body.len(),
        h["content-length"]
            .to_str()
            .unwrap()
            .parse::<usize>()
            .unwrap()
    );
    assert!(body.starts_with(b"GIF89a"));

    let again = || {
        let mut r = get(&uri, Some(&n.cookie));
        r.headers_mut()
            .insert(header::IF_NONE_MATCH, h[header::ETAG].clone());
        r
    };
    let (st, _, body) = send(&b.app, again()).await;
    assert_eq!((st, body.len()), (StatusCode::NOT_MODIFIED, 0));
    // Mất quyền ⇒ bản đang giữ cũng không được xác nhận lại.
    sqlx::query("DELETE FROM memberships WHERE user_id = $1")
        .bind(n.id)
        .execute(&b.e.seeder)
        .await
        .unwrap();
    assert_eq!(send(&b.app, again()).await.0, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn only_own_unused_files_can_be_attached() {
    let Some(b) = start(None, 1 << 30).await else {
        return;
    };
    let c = community(&b.e.seeder, "a").await;
    let c2 = community(&b.e.seeder, "b").await;
    let m = person(&b.e, "M", &[(c, "member", "full"), (c2, "member", "full")]).await;
    let n = person(&b.e, "N", &[(c, "member", "full")]).await;
    let id = put(&b, c, &m).await;
    assert_eq!(dl(&b, id, &m).await, StatusCode::OK);
    assert_eq!(
        dl(&b, id, &n).await,
        StatusCode::NOT_FOUND,
        "chưa đăng: chỉ người tải lên xem được"
    );
    let bad = StatusCode::UNPROCESSABLE_ENTITY;
    // Tệp của người khác, khác cộng đồng, không tồn tại, quá số lượng.
    assert_eq!(
        ask(&b.app, &n, c, "Của người khác", &link(id), None)
            .await
            .0,
        bad
    );
    assert_eq!(
        ask(&b.app, &m, c2, "Khác cộng đồng", &link(id), None)
            .await
            .0,
        bad
    );
    assert_eq!(
        ask(&b.app, &m, c, "Không tồn tại", &link(Uuid::now_v7()), None)
            .await
            .0,
        bad
    );
    let many: String = (0..11).map(|_| link(Uuid::now_v7())).collect();
    assert_eq!(
        ask(&b.app, &m, c, "Quá nhiều tệp", &many, None).await.0,
        bad
    );
    let n_q: i64 = sqlx::query_scalar("SELECT count(*) FROM questions")
        .fetch_one(&b.e.seeder)
        .await
        .unwrap();
    assert_eq!(n_q, 0, "bị từ chối thì không tạo bài");
    // Trong khối mã thì chỉ là chữ.
    assert_eq!(
        ask(
            &b.app,
            &n,
            c,
            "Trong khối mã",
            &format!("`{}`", link(id)),
            None
        )
        .await
        .0,
        StatusCode::CREATED
    );

    assert_eq!(
        ask(&b.app, &m, c, "Dùng lần đầu", &link(id), None).await.0,
        StatusCode::CREATED
    );
    assert_eq!(dl(&b, id, &n).await, StatusCode::OK);
    assert_eq!(
        ask(&b.app, &m, c, "Dùng lần hai", &link(id), None).await.0,
        bad,
        "mỗi tệp thuộc một bài"
    );
    // Đã đăng thì không xóa riêng tệp được; chưa đăng thì được, và người khác không xóa hộ được.
    let uri = format!("/api/attachments/{id}");
    assert_eq!(
        write(&b, Method::DELETE, &uri, &m, json!({})).await.0,
        StatusCode::NOT_FOUND
    );
    let id2 = put(&b, c, &m).await;
    let uri = format!("/api/attachments/{id2}");
    assert_eq!(
        write(&b, Method::DELETE, &uri, &n, json!({})).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        write(&b, Method::DELETE, &uri, &m, json!({})).await.0,
        StatusCode::NO_CONTENT
    );
    assert!(!b.store.path(id2).exists() && b.store.path(id).exists());
}

#[tokio::test]
async fn download_follows_the_content_for_every_kind() {
    let Some(b) = start(None, 1 << 30).await else {
        return;
    };
    let db = &b.e.seeder;
    let c = community(db, "a").await;
    let m = person(&b.e, "M", &[(c, "member", "full")]).await;
    let n = person(&b.e, "N", &[(c, "member", "full")]).await;
    let s = person(&b.e, "S", &[(c, "moderator", "full")]).await;
    let ad = person(&b.e, "AD", &[(c, "admin", "full")]).await;
    let out = person(&b.e, "Out", &[]).await;
    let (st, _, q) = ask(&b.app, &n, c, "Câu hỏi nền", "nội dung nền", None).await;
    assert_eq!(st, StatusCode::CREATED);
    let q = id_of(&q);
    let (st, cat) = write(
        &b,
        Method::POST,
        &format!("/api/communities/{c}/categories"),
        &ad,
        json!({"name": "Chung", "slug": "chung-dd"}),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{cat}");
    let cat = id_of(&cat);
    let ch: Uuid = sqlx::query_scalar("SELECT id FROM channels WHERE community_id = $1")
        .bind(c)
        .fetch_one(db)
        .await
        .unwrap();

    // (đường dẫn tạo, thân, bảng, khóa, bảng cha để xóa thử)
    let mut made = vec![];
    for (uri, title) in [
        (format!("/api/questions/{q}/answers"), false),
        (format!("/api/categories/{cat}/topics"), true),
        (format!("/api/channels/{ch}/chat-topics"), true),
    ] {
        let id = put(&b, c, &m).await;
        let mut body = json!({"body_md": link(id)});
        if title {
            body["title"] = json!("Chủ đề có tệp");
        }
        let (st, t) = write(&b, Method::POST, &uri, &m, body).await;
        assert!(st.is_success(), "{uri}: {t}");
        made.push(id);
    }
    let [ans, post_, chat] = made[..] else {
        panic!()
    };
    for id in [ans, post_, chat] {
        for p in [&m, &n, &s] {
            assert_eq!(dl(&b, id, p).await, StatusCode::OK);
        }
        assert_eq!(dl(&b, id, &out).await, StatusCode::NOT_FOUND);
    }
    // Ẩn nội dung: người khác mất quyền, quản trị vẫn xem được.
    for (table, key, id) in [
        ("answers", "id", ans),
        ("posts", "id", post_),
        ("chat_messages", "uid", chat),
    ] {
        let set = async |st: &str| {
            sqlx::query(&format!("UPDATE {table} SET status = $2 WHERE {key} = (SELECT target_id FROM attachments WHERE id = $1)"))
                .bind(id).bind(st).execute(db).await.unwrap();
        };
        set("hidden").await;
        assert_eq!(dl(&b, id, &n).await, StatusCode::NOT_FOUND, "{table} ẩn");
        assert_eq!(
            dl(&b, id, &s).await,
            StatusCode::OK,
            "{table} ẩn: người duyệt"
        );
        set("deleted").await;
        assert_eq!(
            dl(&b, id, &m).await,
            StatusCode::NOT_FOUND,
            "{table} xóa: cả người tải lên"
        );
        set("visible").await;
        assert_eq!(dl(&b, id, &n).await, StatusCode::OK);
    }
    let third = person(&b.e, "P", &[(c, "member", "full")]).await;
    for id in [ans, post_, chat] {
        assert_eq!(dl(&b, id, &third).await, StatusCode::OK);
    }
    // Ẩn nội dung CHA (câu hỏi, chủ đề, kênh riêng tư) cũng chặn tệp.
    sqlx::query("UPDATE questions SET status = 'hidden' WHERE id = $1")
        .bind(q)
        .execute(db)
        .await
        .unwrap();
    sqlx::query("UPDATE topics SET status = 'hidden'")
        .execute(db)
        .await
        .unwrap();
    sqlx::query("UPDATE channels SET is_private = true WHERE id = $1")
        .bind(ch)
        .execute(db)
        .await
        .unwrap();
    for id in [ans, post_, chat] {
        assert_eq!(
            dl(&b, id, &third).await,
            StatusCode::NOT_FOUND,
            "nội dung cha không xem được"
        );
    }
}

#[tokio::test]
async fn editing_detaches_and_reviewers_still_see_the_file() {
    let Some(b) = start(None, 1 << 30).await else {
        return;
    };
    let c = community(&b.e.seeder, "a").await;
    let m = person(&b.e, "M", &[(c, "member", "full")]).await;
    let n = person(&b.e, "N", &[(c, "member", "full")]).await;
    let s = person(&b.e, "S", &[(c, "moderator", "full")]).await;
    let id = put(&b, c, &m).await;
    let q = id_of(
        &ask(&b.app, &m, c, "Câu hỏi có tệp", &link(id), None)
            .await
            .2,
    );
    let uri = format!("/api/questions/{q}");
    let (st, _) = write(
        &b,
        Method::POST,
        &format!("/api/flags/question/{q}"),
        &n,
        json!({"reason": "Tệp không phù hợp"}),
    )
    .await;
    assert!(st.is_success());
    // Sửa chữ mà giữ tệp: không ảnh hưởng.
    let (st, t) = write(
        &b,
        Method::PATCH,
        &uri,
        &m,
        json!({"body_md": format!("{} thêm", link(id))}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{t}");
    assert_eq!(dl(&b, id, &n).await, StatusCode::OK);
    // Người duyệt sửa bài của người khác cũng giữ được tệp.
    let (st, t) = write(
        &b,
        Method::PATCH,
        &uri,
        &s,
        json!({"body_md": format!("{} sửa hộ", link(id)), "reason": "sửa lỗi gõ"}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{t}");
    // Bỏ tệp ra.
    let (st, _) = write(
        &b,
        Method::PATCH,
        &uri,
        &m,
        json!({"body_md": "không còn tệp"}),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(dl(&b, id, &n).await, StatusCode::NOT_FOUND);
    assert_eq!(
        dl(&b, id, &s).await,
        StatusCode::OK,
        "người duyệt vẫn xem được chứng cứ"
    );
    let (_, _, rq) = send(
        &b.app,
        get(
            &format!("/api/communities/{c}/review-queue"),
            Some(&s.cookie),
        ),
    )
    .await;
    let rq: Value = serde_json::from_str(&rq).unwrap();
    assert_eq!(rq["items"][0]["attachments"][0]["id"], json!(id));
    let snap = rq["items"][0]["snapshot"].as_str().unwrap();
    assert!(
        snap.contains("[Tệp: x]") && !snap.contains(&id.to_string()),
        "{snap}"
    );
    // Thêm lại chính tệp đó vào chính bài đó thì được; vào bài khác thì không.
    assert_eq!(
        ask(&b.app, &m, c, "Bài khác", &link(id), None).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (st, _) = write(&b, Method::PATCH, &uri, &m, json!({"body_md": link(id)})).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(dl(&b, id, &n).await, StatusCode::OK);
    let clean: bool = sqlx::query_scalar(
        "SELECT NOT detached AND purge_after IS NULL FROM attachments WHERE id = $1",
    )
    .bind(id)
    .fetch_one(&b.e.seeder)
    .await
    .unwrap();
    assert!(clean);
}

#[tokio::test]
async fn quota_holds_under_concurrency_and_disk_cap_is_enforced() {
    let Some(b) = start(Some(3_500), 1 << 30).await else {
        return;
    };
    let c = community(&b.e.seeder, "a").await;
    let m = person(&b.e, "M", &[(c, "member", "full")]).await;
    let n = person(&b.e, "N", &[(c, "member", "full")]).await;
    let mut js = tokio::task::JoinSet::new();
    for _ in 0..12 {
        js.spawn(
            b.app
                .clone()
                .oneshot(up(c, "a.pdf", Some(&m.cookie), pdf(1_000))),
        );
    }
    let mut st = vec![];
    while let Some(r) = js.join_next().await {
        st.push(r.unwrap().unwrap().status());
    }
    let count = |s| st.iter().filter(|x| **x == s).count();
    assert_eq!(
        (count(StatusCode::CREATED), count(StatusCode::CONFLICT)),
        (3, 9),
        "{st:?}"
    );
    assert_eq!(on_disk(&b.dir), 3, "lượt bị từ chối không để lại tệp");
    assert_eq!(
        send(&b.app, up(c, "a.pdf", Some(&n.cookie), pdf(1_000)))
            .await
            .0,
        StatusCode::CREATED,
        "hạn mức tính theo người"
    );

    // Trần toàn hệ thống; mở lại thư mục thì tính lại từ đĩa.
    let mut state = b.e.state.clone();
    state.uploads = Uploads::open(b.dir.clone(), 4_500).await.unwrap();
    let app = community_api::router(state);
    assert_eq!(
        send(&app, up(c, "a.pdf", Some(&n.cookie), pdf(1_000)))
            .await
            .0,
        StatusCode::SERVICE_UNAVAILABLE
    );
    assert_eq!(on_disk(&b.dir), 4);
    assert_eq!(
        send(&app, up(c, "a.pdf", Some(&n.cookie), pdf(400)))
            .await
            .0,
        StatusCode::CREATED
    );
}

#[tokio::test]
async fn sweep_removes_unused_files_and_honours_restore() {
    let Some(b) = start(None, 1 << 30).await else {
        return;
    };
    let db = &b.e.seeder;
    let c = community(db, "a").await;
    let m = person(&b.e, "M", &[(c, "member", "full")]).await;
    let (fresh, old, used, gone) = (
        put(&b, c, &m).await,
        put(&b, c, &m).await,
        put(&b, c, &m).await,
        put(&b, c, &m).await,
    );
    ask(&b.app, &m, c, "Bài còn dùng", &link(used), None).await;
    let q = id_of(&ask(&b.app, &m, c, "Bài sẽ xóa", &link(gone), None).await.2);
    let run = async || sweep(&b.e.worker, &b.store).await.unwrap();
    let due = async |id: Uuid| {
        sqlx::query("UPDATE attachments SET purge_after = now() - interval '1 minute' WHERE id = $1 AND purge_after IS NOT NULL")
            .bind(id).execute(db).await.unwrap();
    };
    let status = async |s: &str| {
        sqlx::query("UPDATE questions SET status = $2 WHERE id = $1")
            .bind(q)
            .bind(s)
            .execute(db)
            .await
            .unwrap();
    };
    assert_eq!(run().await, 0);
    due(old).await;
    assert_eq!(run().await, 1);
    assert!(!b.store.path(old).exists() && b.store.path(fresh).exists());
    // Tệp hết hạn thì không gắn vào bài được nữa.
    due(fresh).await;
    assert_eq!(
        ask(&b.app, &m, c, "Tệp hết hạn", &link(fresh), None)
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(run().await, 1);

    // Bài bị xóa: hẹn 30 ngày; khôi phục thì hủy hẹn; xóa hẳn và quá hạn thì dọn.
    let days = async || -> Option<f64> {
        sqlx::query_scalar("SELECT (extract(epoch FROM purge_after - now()) / 86400)::float8 FROM attachments WHERE id = $1")
            .bind(gone).fetch_one(db).await.unwrap()
    };
    status("deleted").await;
    assert_eq!(run().await, 0);
    assert!((29.0..=30.0).contains(&days().await.unwrap()));
    status("open").await;
    due(gone).await; // kể cả khi đã quá hạn, khôi phục trước lượt dọn thì vẫn giữ
    assert_eq!(run().await, 0);
    assert_eq!(days().await, None);
    status("deleted").await;
    run().await;
    due(gone).await;
    assert_eq!(run().await, 1);
    assert!(!b.store.path(gone).exists() && b.store.path(used).exists());

    // Tệp mồ côi: chỉ xóa tệp đủ tuổi, không có trong bảng, đúng dạng tên; thứ khác để yên.
    let stray = Uuid::now_v7();
    std::fs::create_dir_all(b.store.path(stray).parent().unwrap()).unwrap();
    std::fs::write(b.store.path(stray), b"x").unwrap();
    std::fs::write(b.dir.join("GHI-CHU.txt"), b"x").unwrap();
    assert_eq!(
        sweep_strays(&b.e.worker, &b.store, Duration::from_secs(3600))
            .await
            .unwrap(),
        0
    );
    assert_eq!(
        sweep_strays(&b.e.worker, &b.store, Duration::ZERO)
            .await
            .unwrap(),
        1
    );
    assert!(
        !b.store.path(stray).exists()
            && b.store.path(used).exists()
            && b.dir.join("GHI-CHU.txt").exists()
    );
    std::fs::remove_file(b.dir.join("GHI-CHU.txt")).unwrap();
}

/// Lớp RLS, độc lập với service.
#[tokio::test]
async fn rls_limits_rows_even_without_the_service() {
    let Some(b) = start(None, 1 << 30).await else {
        return;
    };
    let db = &b.e.seeder;
    let c = community(db, "a").await;
    let m = person(&b.e, "M", &[(c, "member", "full")]).await;
    let n = person(&b.e, "N", &[(c, "member", "full")]).await;
    let ro = person(&b.e, "RO", &[(c, "member", "readonly")]).await;
    let out = person(&b.e, "Out", &[]).await;
    let (loose, used, chat) = (
        put(&b, c, &m).await,
        put(&b, c, &m).await,
        put(&b, c, &m).await,
    );
    ask(&b.app, &m, c, "Bài có tệp", &link(used), None).await;
    let ch: Uuid = sqlx::query_scalar("SELECT id FROM channels WHERE community_id = $1")
        .bind(c)
        .fetch_one(db)
        .await
        .unwrap();
    let (st, t) = write(
        &b,
        Method::POST,
        &format!("/api/channels/{ch}/chat-topics"),
        &m,
        json!({"title": "Chủ đề chat", "body_md": link(chat)}),
    )
    .await;
    assert!(st.is_success(), "{t}");
    let seen = async |u: Uuid| -> i64 {
        let mut tx = b.e.db.begin_as(u).await.unwrap();
        sqlx::query_scalar("SELECT count(*) FROM attachments")
            .fetch_one(&mut *tx)
            .await
            .unwrap()
    };
    assert_eq!(
        (
            seen(m.id).await,
            seen(n.id).await,
            seen(ro.id).await,
            seen(out.id).await
        ),
        (3, 2, 2, 0)
    );
    sqlx::query("UPDATE channels SET is_private = true WHERE id = $1")
        .bind(ch)
        .execute(db)
        .await
        .unwrap();
    assert_eq!(seen(n.id).await, 1, "tệp trong kênh riêng tư");
    let exec = async |u: Uuid, sql: String| {
        let mut tx = b.e.db.begin_as(u).await.unwrap();
        sqlx::query(&sql)
            .execute(&mut *tx)
            .await
            .map(|r| r.rows_affected())
    };
    for u in [ro.id, out.id] {
        assert_eq!(
            exec(u, "UPDATE attachments SET detached = true".into())
                .await
                .unwrap(),
            0
        );
    }
    assert_eq!(
        exec(
            n.id,
            format!("DELETE FROM attachments WHERE id IN ('{loose}','{used}')")
        )
        .await
        .unwrap(),
        0
    );
    assert_eq!(
        exec(m.id, format!("DELETE FROM attachments WHERE id = '{used}'"))
            .await
            .unwrap(),
        0,
        "đã đăng"
    );
    let ins = |u: Uuid| {
        format!(
            "INSERT INTO attachments(id,community_id,uploader_id,kind,mime,name,size_bytes,sha256) VALUES (gen_random_uuid(),'{c}','{u}','pdf','application/pdf','a.pdf',1,'x')"
        )
    };
    assert!(exec(m.id, ins(m.id)).await.is_ok());
    assert!(exec(m.id, ins(n.id)).await.is_err(), "giả danh người khác");
    assert!(exec(ro.id, ins(ro.id)).await.is_err() && exec(out.id, ins(out.id)).await.is_err());
}

/// T8: một người mở nhiều lượt tải lên rồi không gửi gì không được chiếm hết lượt của mọi người.
#[tokio::test]
async fn stalled_uploads_of_one_person_do_not_block_others() {
    let Some(b) = start(None, 1 << 30).await else {
        return;
    };
    let c = community(&b.e.seeder, "a").await;
    let slow = person(&b.e, "Cham", &[(c, "member", "full")]).await;
    let other = person(&b.e, "Khac", &[(c, "member", "full")]).await;
    let hang = || {
        let never = futures_util::stream::pending::<Result<axum::body::Bytes, std::io::Error>>();
        Request::post(format!("/api/communities/{c}/attachments?name=a.pdf"))
            .header("origin", ORIGIN)
            .header(header::COOKIE, &slow.cookie)
            .body(Body::from_stream(never))
            .unwrap()
    };
    let stuck: Vec<_> = (0..3)
        .map(|_| tokio::spawn(b.app.clone().oneshot(hang())))
        .collect();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let (st, _, _) = send(&b.app, up(c, "a.pdf", Some(&slow.cookie), pdf(99))).await;
    assert_eq!(st, StatusCode::TOO_MANY_REQUESTS);
    put(&b, c, &other).await;
    // Ngắt kết nối thì lượt được trả lại.
    for t in stuck {
        t.abort();
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    put(&b, c, &slow).await;
}

/// D11: PDF chưa quét hoặc bị chặn không tải được bởi BẤT KỲ ai; người ngoài vẫn chỉ thấy 404.
#[tokio::test]
async fn unscanned_or_blocked_files_are_closed_to_everyone() {
    let Some(b) = start(None, 1 << 30).await else {
        return;
    };
    let c = community(&b.e.seeder, "a").await;
    let m = person(&b.e, "M", &[(c, "member", "full")]).await;
    let ad = person(&b.e, "AD", &[(c, "admin", "full")]).await;
    let out = person(&b.e, "Out", &[]).await;
    let id = put_pending(&b, c, &m).await;
    assert_eq!(dl(&b, id, &m).await, StatusCode::CONFLICT, "chưa đăng");
    let (st, _, t) = ask(&b.app, &m, c, "Bài có tệp chờ quét", &link(id), None).await;
    assert_eq!(st, StatusCode::CREATED, "vẫn đăng được khi đang chờ: {t}");
    for state in ["pending", "infected", "encrypted", "unscannable"] {
        set_scan(&b, id, state).await;
        for p in [&m, &ad] {
            assert_eq!(dl(&b, id, p).await, StatusCode::CONFLICT, "{state}");
        }
        assert_eq!(dl(&b, id, &out).await, StatusCode::NOT_FOUND, "{state}");
        // ETag đoán được không phải là đường vòng (304 cũng là câu trả lời "được phép").
        let mut r = get(&format!("/api/attachments/{id}"), Some(&m.cookie));
        r.headers_mut().insert(
            header::IF_NONE_MATCH,
            format!("\"{}\"", id.simple()).parse().unwrap(),
        );
        assert_eq!(send(&b.app, r).await.0, StatusCode::CONFLICT);
    }
    set_scan(&b, id, "clean").await;
    assert_eq!(dl(&b, id, &ad).await, StatusCode::OK);

    // Tệp đã bị chặn thì không đăng được nữa; bài đã có sẵn tệp bị chặn vẫn sửa được phần khác.
    let bad = put_pending(&b, c, &m).await;
    set_scan(&b, bad, "encrypted").await;
    let (st, _, t) = ask(&b.app, &m, c, "Bài có tệp bị chặn", &link(bad), None).await;
    assert_eq!(st, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(t.contains("bị chặn"), "{t}");
}

#[tokio::test]
async fn scan_states_only_cover_visible_files() {
    let Some(b) = start(None, 1 << 30).await else {
        return;
    };
    let c = community(&b.e.seeder, "a").await;
    let m = person(&b.e, "M", &[(c, "member", "full")]).await;
    let n = person(&b.e, "N", &[(c, "member", "full")]).await;
    let (loose, used) = (put_pending(&b, c, &m).await, put(&b, c, &m).await);
    ask(&b.app, &m, c, "Bài có tệp", &link(used), None).await;
    let states = async |who: Option<&str>, ids: String| {
        let (st, _, t) = send(
            &b.app,
            get(&format!("/api/attachments/scan?ids={ids}"), who),
        )
        .await;
        (st, t)
    };
    let both = format!("{loose},{used}");
    assert_eq!(states(None, both.clone()).await.0, StatusCode::UNAUTHORIZED);
    let (_, t) = states(Some(&m.cookie), both.clone()).await;
    assert!(t.contains("pending") && t.contains("clean"), "{t}");
    let (st, t) = states(Some(&n.cookie), both).await;
    assert_eq!(st, StatusCode::OK);
    assert!(
        !t.contains(&loose.to_string()) && t.contains(&used.to_string()),
        "{t}"
    );
    for bad in [
        "".to_string(),
        "x".into(),
        vec![used.to_string(); 51].join(","),
    ] {
        assert_eq!(
            states(Some(&m.cookie), bad).await.0,
            StatusCode::BAD_REQUEST
        );
    }
}

/// Tệp bị chặn bị xóa khỏi đĩa, hàng còn lại để điều tra và không tính vào hạn mức.
#[tokio::test]
async fn blocked_files_leave_the_disk_and_the_quota() {
    let Some(b) = start(Some(600), 1 << 30).await else {
        return;
    };
    let c = community(&b.e.seeder, "a").await;
    let m = person(&b.e, "M", &[(c, "member", "full")]).await;
    let id = put_pending(&b, c, &m).await;
    sweep(&b.e.worker, &b.store).await.unwrap();
    assert_eq!(on_disk(&b.dir), 1, "đang chờ thì giữ");
    set_scan(&b, id, "infected").await;
    assert_eq!(sweep(&b.e.worker, &b.store).await.unwrap(), 1);
    assert_eq!(on_disk(&b.dir), 0);
    assert_eq!(
        sweep(&b.e.worker, &b.store).await.unwrap(),
        0,
        "chỉ một lần"
    );
    let gone: bool = sqlx::query_scalar("SELECT file_gone FROM attachments WHERE id = $1")
        .bind(id)
        .fetch_one(&b.e.seeder)
        .await
        .unwrap();
    assert!(gone);
    put_pending(&b, c, &m).await; // 500 + 500 > 600 nếu tệp bị chặn còn tính
}

/// API có lỗi cũng không tự mở được một PDF: DB không cho nó ghi kết quả quét.
#[tokio::test]
async fn the_api_role_cannot_mark_a_pdf_clean() {
    let Some(b) = start(None, 1 << 30).await else {
        return;
    };
    let c = community(&b.e.seeder, "a").await;
    let m = person(&b.e, "M", &[(c, "member", "full")]).await;
    let id = put_pending(&b, c, &m).await;
    let run = async |sql: String| {
        let mut tx = b.e.db.begin_as(m.id).await.unwrap();
        sqlx::query(&sql)
            .execute(&mut *tx)
            .await
            .unwrap_err()
            .to_string()
    };
    let e = run(format!(
        "UPDATE attachments SET scan = 'clean' WHERE id = '{id}'"
    ))
    .await;
    assert!(e.contains("permission denied"), "{e}");
    let e = run(format!(
        "INSERT INTO attachments(id,community_id,uploader_id,kind,mime,name,size_bytes,sha256,scan)
         VALUES ('{}','{c}','{}','pdf','application/pdf','a',1,'x','clean')",
        Uuid::now_v7(),
        m.id
    ))
    .await;
    assert!(e.contains("row-level security"), "{e}");
}
