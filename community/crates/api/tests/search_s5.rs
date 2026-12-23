#![allow(clippy::unwrap_used, clippy::expect_used)]
//! S5: tìm kiếm + gợi ý trùng lặp qua HTTP + DB thật (tiếng Việt có/không dấu, lọc quyền, cú pháp, snippet an toàn).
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

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

struct W {
    e: Env,
    x: Uuid,
    y: Uuid,
    a: Person,
    b: Person,
    ad: Person,
    ro: Person,
    out: Person,
    q1: Uuid, // "Quy trình kiểm toán nội bộ gồm những bước nào?"
    ans1: Uuid,
    topic: Uuid,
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
    let a = person(&e, "Nguyễn Văn An", &[(x, "member", "full")]).await;
    let b = person(&e, "Trần Thị Bình", &[(x, "member", "full")]).await;
    let ad = person(&e, "Admin", &[(x, "admin", "full")]).await;
    let ro = person(&e, "RO", &[(x, "member", "readonly")]).await;
    let out = person(&e, "Out", &[(y, "member", "full")]).await;
    let (st, t) = call(
        &e.app,
        "POST",
        &format!("/api/communities/{x}/tags"),
        Some(&ad),
        Some(json!({"slug": "iso-27001", "name": "ISO 27001"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{t}");
    let (st, q) = call(&e.app, "POST", &format!("/api/communities/{x}/questions"), Some(&a), Some(json!({"title": "Quy trình kiểm toán nội bộ gồm những bước nào?", "body_md": "Mình cần hiểu rõ **phạm vi** đánh giá.", "tags": ["iso-27001"]}))).await;
    assert_eq!(st, StatusCode::CREATED, "{q}");
    let q1 = uid(&q);
    let (st, an) = call(
        &e.app,
        "POST",
        &format!("/api/questions/{q1}/answers"),
        Some(&b),
        Some(json!({"body_md": "Bắt đầu bằng việc lập kế hoạch rồi thu thập bằng chứng."})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{an}");
    let ans1 = uid(&an);
    let (st, cat) = call(
        &e.app,
        "POST",
        &format!("/api/communities/{x}/categories"),
        Some(&ad),
        Some(json!({"slug": "chung", "name": "Chung"})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED);
    let (st, tp) = call(&e.app, "POST", &format!("/api/categories/{}/topics", uid(&cat)), Some(&b), Some(json!({"title": "Thảo luận về đánh giá rủi ro", "body_md": "Chúng ta nên ưu tiên tài sản thông tin nào?"}))).await;
    assert_eq!(st, StatusCode::CREATED, "{tp}");
    Some(W {
        e,
        x,
        y,
        a,
        b,
        ad,
        ro,
        out,
        q1,
        ans1,
        topic: uid(&tp),
    })
}

async fn s(w: &W, p: &Person, q: &str, community: Option<Uuid>) -> (StatusCode, Value) {
    let c = community
        .map(|c| format!("&community_id={c}"))
        .unwrap_or_default();
    call(
        &w.e.app,
        "GET",
        &format!("/api/search?q={}{c}", enc(q)),
        Some(p),
        None,
    )
    .await
}

fn kinds(v: &Value) -> Vec<String> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["kind"].as_str().unwrap().to_string())
        .collect()
}

#[tokio::test]
async fn vietnamese_with_and_without_diacritics_matches_all_kinds() {
    let Some(w) = world().await else {
        eprintln!("SKIPPED s5 tests: env not set");
        return;
    };
    for q in [
        "kiem toan",
        "kiểm toán",
        "KIỂM TOÁN",
        "Kiem Toan noi bo",
        "kiểm toan nội bo",
    ] {
        let (st, v) = s(&w, &w.b, q, Some(w.x)).await;
        assert_eq!(st, StatusCode::OK, "{q}: {v}");
        let items = v["items"].as_array().unwrap();
        assert!(
            items
                .iter()
                .any(|i| i["kind"] == "question" && i["id"] == w.q1.to_string()),
            "{q}: {v}"
        );
    }
    // Nội dung câu trả lời, nội dung câu hỏi, post diễn đàn, tiêu đề topic.
    let (_, v) = s(&w, &w.a, "thu thap bang chung", Some(w.x)).await;
    assert_eq!(kinds(&v), ["answer"], "{v}");
    assert_eq!(v["items"][0]["id"], w.ans1.to_string());
    assert_eq!(
        v["items"][0]["question_id"],
        w.q1.to_string(),
        "kết quả answer trỏ về câu hỏi"
    );
    let (_, v) = s(&w, &w.a, "pham vi danh gia", Some(w.x)).await;
    assert_eq!(kinds(&v), ["question"], "{v}");
    let (_, v) = s(&w, &w.a, "tai san thong tin", Some(w.x)).await;
    assert_eq!(kinds(&v), ["post"], "{v}");
    assert_eq!(v["items"][0]["topic_id"], w.topic.to_string());
    assert_eq!(v["items"][0]["post_number"], 1);
    let (_, v) = s(&w, &w.a, "danh gia rui ro", Some(w.x)).await;
    assert!(kinds(&v).contains(&"topic".to_string()), "{v}");
    // Highlight không dấu ↔ có dấu; không có kết quả thì rỗng.
    let (_, v) = s(&w, &w.a, "kiem toan", Some(w.x)).await;
    assert!(
        v["items"][0]["title_html"]
            .as_str()
            .unwrap()
            .contains("<mark>kiểm</mark> <mark>toán</mark>"),
        "{v}"
    );
    let (st, v) = s(&w, &w.a, "khongcotukhoanaocaphnay", Some(w.x)).await;
    assert_eq!(
        (
            st,
            v["items"].as_array().unwrap().len(),
            v["has_more"].clone()
        ),
        (StatusCode::OK, 0, json!(false))
    );
    // Ký tự đặc biệt của tsquery / SQL không gây lỗi.
    for q in [
        "a & b | !c",
        "kiem:* toan",
        "'; DROP TABLE questions; --",
        "(((",
        "\\\\",
        "%_",
    ] {
        assert_eq!(s(&w, &w.a, q, Some(w.x)).await.0, StatusCode::OK, "{q}");
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT count(*) FROM questions")
            .fetch_one(&w.e.seeder)
            .await
            .unwrap(),
        1
    );
    let _ = w.y;
}

#[tokio::test]
async fn permissions_always_filter_results() {
    let Some(w) = world().await else { return };
    // Người ngoài community: không thấy gì (toàn cục) và 404 khi chỉ định community.
    let (st, v) = s(&w, &w.out, "kiem toan", None).await;
    assert_eq!(
        (st, v["items"].as_array().unwrap().len()),
        (StatusCode::OK, 0),
        "{v}"
    );
    assert_eq!(
        s(&w, &w.out, "kiem toan", Some(w.x)).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&w.e.app, "GET", "/api/search?q=kiem", None, None)
            .await
            .0,
        StatusCode::UNAUTHORIZED
    );
    // Thành viên chỉ đọc vẫn tìm được.
    assert!(
        !s(&w, &w.ro, "kiem toan", Some(w.x)).await.1["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    // Thành viên ở 2 community: global thấy cả hai, lọc đúng theo community_id.
    let uy = person(
        &w.e,
        "Hai nơi",
        &[(w.x, "member", "full"), (w.y, "member", "full")],
    )
    .await;
    let (_, qy) = call(
        &w.e.app,
        "POST",
        &format!("/api/communities/{}/questions", w.y),
        Some(&uy),
        Some(json!({"title": "Kiểm toán bên cộng đồng Y", "body_md": "nội dung y"})),
    )
    .await;
    let (_, v) = s(&w, &uy, "kiem toan", None).await;
    assert_eq!(v["items"].as_array().unwrap().len(), 2, "{v}");
    let (_, v) = s(&w, &uy, "kiem toan", Some(w.y)).await;
    assert_eq!(
        (
            v["items"].as_array().unwrap().len(),
            v["items"][0]["id"].clone()
        ),
        (1, json!(uid(&qy).to_string()))
    );
    let (_, v) = s(&w, &w.out, "kiem toan", None).await;
    assert_eq!(
        v["items"].as_array().unwrap().len(),
        1,
        "người ở Y chỉ thấy câu hỏi của Y"
    );
    // Trạng thái nội dung: hidden/pending/deleted câu hỏi; hidden câu trả lời; removed post/topic không xuất hiện.
    for st in ["hidden", "pending", "deleted"] {
        sqlx::query("UPDATE questions SET status=$2 WHERE id=$1")
            .bind(w.q1)
            .bind(st)
            .execute(&w.e.seeder)
            .await
            .unwrap();
        let (_, v) = s(&w, &w.ad, "kiem toan", Some(w.x)).await;
        assert!(
            !v["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|i| i["id"] == w.q1.to_string()),
            "{st}"
        );
        let (_, v) = s(&w, &w.ad, "thu thap bang chung", Some(w.x)).await;
        assert!(
            v["items"].as_array().unwrap().is_empty(),
            "câu trả lời của câu hỏi {st} không được lộ qua search"
        );
    }
    sqlx::query("UPDATE questions SET status='open' WHERE id=$1")
        .bind(w.q1)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    sqlx::query("UPDATE answers SET status='hidden' WHERE id=$1")
        .bind(w.ans1)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert!(
        s(&w, &w.a, "thu thap bang chung", Some(w.x)).await.1["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    sqlx::query("UPDATE posts SET status='removed' WHERE topic_id=$1")
        .bind(w.topic)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    sqlx::query("UPDATE topics SET status='removed' WHERE id=$1")
        .bind(w.topic)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert!(
        s(&w, &w.a, "danh gia rui ro", Some(w.x)).await.1["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        s(&w, &w.a, "tai san thong tin", Some(w.x)).await.1["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    // Bị suspend (toàn hệ thống) hoặc hết hạn membership: không thấy gì.
    sqlx::query("INSERT INTO user_sanctions(user_id, kind, reason, created_by) VALUES ($1,'suspend','test',$2)").bind(w.b.id).bind(w.ad.id).execute(&w.e.seeder).await.unwrap();
    assert!(
        s(&w, &w.b, "kiem toan", None).await.1["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert_eq!(
        s(&w, &w.b, "kiem toan", Some(w.x)).await.0,
        StatusCode::NOT_FOUND
    );
    sqlx::query("UPDATE memberships SET valid_to = now() - interval '1 minute' WHERE user_id=$1")
        .bind(w.a.id)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(
        s(&w, &w.a, "kiem toan", Some(w.x)).await.0,
        StatusCode::NOT_FOUND
    );
    assert!(
        s(&w, &w.a, "kiem toan", None).await.1["items"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn query_syntax_filters() {
    let Some(w) = world().await else { return };
    // Câu hỏi thứ hai: không tag, do Bình hỏi, chưa có trả lời.
    let (_, q2) = call(
        &w.e.app,
        "POST",
        &format!("/api/communities/{}/questions", w.x),
        Some(&w.b),
        Some(json!({"title": "Kiểm toán viên cần chứng chỉ gì?", "body_md": "câu hỏi khác"})),
    )
    .await;
    let q2 = uid(&q2);
    let ids = |v: &Value| -> Vec<String> {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|i| i["kind"] == "question")
            .map(|i| i["id"].as_str().unwrap().to_string())
            .collect()
    };
    let (_, v) = s(&w, &w.a, "kiem toan", Some(w.x)).await;
    assert_eq!(ids(&v).len(), 2);
    let (_, v) = s(&w, &w.a, "kiem toan tag:iso-27001", Some(w.x)).await;
    assert_eq!(ids(&v), [w.q1.to_string()]);
    assert!(
        !kinds(&v).contains(&"topic".to_string()),
        "tag: chỉ áp dụng Q&A"
    );
    let (_, v) = s(&w, &w.a, r#"kiem toan user:"Trần Thị Bình""#, Some(w.x)).await;
    assert_eq!(ids(&v), [q2.to_string()]);
    let (_, v) = s(&w, &w.a, "kiem toan user:tran thi binh", Some(w.x)).await;
    assert!(
        ids(&v).is_empty() || ids(&v) == [q2.to_string()],
        "user: không ngoặc kép chỉ lấy một từ ⇒ không khớp tên đầy đủ"
    );
    let (_, v) = s(&w, &w.a, "user:\"tran thi binh\" kiem", Some(w.x)).await;
    assert_eq!(
        ids(&v),
        [q2.to_string()],
        "user: không phân biệt dấu/hoa thường"
    );
    let (_, v) = s(&w, &w.a, "kiem toan is:unanswered", Some(w.x)).await;
    assert_eq!(ids(&v), [q2.to_string()]);
    let (_, v) = s(&w, &w.a, "kiem toan is:answered", Some(w.x)).await;
    assert!(ids(&v).is_empty(), "chưa có đáp án được chấp nhận");
    call(
        &w.e.app,
        "PUT",
        &format!("/api/questions/{}/accepted-answer", w.q1),
        Some(&w.a),
        Some(json!({"answer_id": w.ans1})),
    )
    .await;
    let (_, v) = s(&w, &w.a, "kiem toan is:answered", Some(w.x)).await;
    assert_eq!(ids(&v), [w.q1.to_string()]);
    // Chỉ có bộ lọc (không từ khóa).
    let (st, v) = s(&w, &w.a, "tag:iso-27001", Some(w.x)).await;
    assert_eq!(
        (st, ids(&v)),
        (StatusCode::OK, vec![w.q1.to_string()]),
        "{v}"
    );
    let (_, v) = s(&w, &w.a, "tag:khong-ton-tai", Some(w.x)).await;
    assert!(v["items"].as_array().unwrap().is_empty());
    // Giới hạn đầu vào.
    for q in ["", "   ", &"a".repeat(201), "a b c d e f g h i"] {
        assert_eq!(
            s(&w, &w.a, q, Some(w.x)).await.0,
            StatusCode::UNPROCESSABLE_ENTITY,
            "{q:?}"
        );
    }
    // Phân trang.
    let (_, v) = call(
        &w.e.app,
        "GET",
        &format!(
            "/api/search?q={}&community_id={}&limit=1",
            enc("kiem toan"),
            w.x
        ),
        Some(&w.a),
        None,
    )
    .await;
    assert_eq!(
        (v["items"].as_array().unwrap().len(), v["has_more"].clone()),
        (1, json!(true))
    );
    let first = v["items"][0]["id"].clone();
    let (_, v) = call(
        &w.e.app,
        "GET",
        &format!(
            "/api/search?q={}&community_id={}&limit=1&offset=1",
            enc("kiem toan"),
            w.x
        ),
        Some(&w.a),
        None,
    )
    .await;
    assert_ne!(v["items"][0]["id"], first, "trang 2 khác trang 1");
    assert_eq!(
        call(
            &w.e.app,
            "GET",
            &format!(
                "/api/search?q=kiem&community_id={}&offset=100000&limit=100000",
                w.x
            ),
            Some(&w.a),
            None
        )
        .await
        .0,
        StatusCode::OK,
        "offset/limit được kẹp"
    );
}

#[tokio::test]
async fn snippets_never_contain_raw_html() {
    let Some(w) = world().await else { return };
    let evil = "<img src=x onerror=alert(1)> kiểm toán <script>alert(2)</script> & \"q\"";
    let (st, q) = call(
        &w.e.app,
        "POST",
        &format!("/api/communities/{}/questions", w.x),
        Some(&w.a),
        Some(json!({"title": "Kiểm toán <b>đậm</b> <script>x</script>", "body_md": evil})),
    )
    .await;
    assert_eq!(st, StatusCode::CREATED, "{q}");
    let (_, v) = s(&w, &w.b, "kiem toan", Some(w.x)).await;
    for it in v["items"].as_array().unwrap() {
        for f in ["title_html", "snippet_html"] {
            let h = it[f].as_str().unwrap();
            let stripped = h.replace("<mark>", "").replace("</mark>", "");
            assert!(
                !stripped.contains('<') && !stripped.contains('>'),
                "{f}: {h}"
            );
        }
    }
    assert!(v["items"].as_array().unwrap().iter().any(|i| {
        i["snippet_html"]
            .as_str()
            .unwrap()
            .contains("&lt;script&gt;")
    }));
}

#[tokio::test]
async fn similar_questions_suggestions() {
    let Some(w) = world().await else { return };
    let url = |t: &str| {
        format!(
            "/api/communities/{}/similar-questions?title={}",
            w.x,
            enc(t)
        )
    };
    for t in [
        "kiem toan noi bo",
        "Kiểm toán nội bộ",
        "quy trinh kiem toan",
        "kiểm toan nộ bộ gôm nhưng bước",
    ] {
        let (st, v) = call(&w.e.app, "GET", &url(t), Some(&w.b), None).await;
        assert_eq!(st, StatusCode::OK, "{t}: {v}");
        assert_eq!(v[0]["id"], w.q1.to_string(), "{t}: {v}");
        assert!(v[0]["similarity"].as_f64().unwrap() >= 0.5);
    }
    let (_, v) = call(
        &w.e.app,
        "GET",
        &url("lập trình hướng đối tượng"),
        Some(&w.b),
        None,
    )
    .await;
    assert!(
        v.as_array().unwrap().is_empty(),
        "không liên quan ⇒ không gợi ý: {v}"
    );
    assert_eq!(
        call(&w.e.app, "GET", &url("kiem toan"), Some(&w.out), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&w.e.app, "GET", &url("ab"), Some(&w.a), None).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        call(&w.e.app, "GET", &url("kiem toan"), None, None).await.0,
        StatusCode::UNAUTHORIZED
    );
    // Câu hỏi bị ẩn không được gợi ý.
    sqlx::query("UPDATE questions SET status='hidden' WHERE id=$1")
        .bind(w.q1)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    let (_, v) = call(&w.e.app, "GET", &url("kiem toan noi bo"), Some(&w.b), None).await;
    assert!(v.as_array().unwrap().is_empty());
}

#[tokio::test]
async fn search_role_is_read_only_and_guard_rejects_unsafe_roles() {
    let Some(w) = world().await else { return };
    // Role tìm kiếm thật sự không ghi được và không đọc được bảng nhạy cảm.
    let hp = std::env::var("TEST_HOST_PORT").unwrap();
    let name: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&w.e.seeder)
        .await
        .unwrap();
    let sp = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&format!("postgres://community_search@{hp}/{name}"))
        .await
        .unwrap();
    for sql in [
        "INSERT INTO tags(id, community_id, slug, name) VALUES (gen_random_uuid(), (SELECT id FROM communities LIMIT 1), 'x', 'x')",
        "UPDATE questions SET score = 99",
        "DELETE FROM answers",
        "SELECT token_hash FROM sessions",
        "SELECT * FROM outbox",
        "SELECT lms_user_id FROM users",
        "SELECT body_md FROM content_revisions",
    ] {
        assert!(
            sqlx::query(sql).execute(&sp).await.is_err(),
            "role tìm kiếm không được phép: {sql}"
        );
    }
    assert!(
        sqlx::query("SELECT id, display_name FROM users")
            .execute(&sp)
            .await
            .is_ok()
    );
    // Guard từ chối role có quyền ghi (community_app) khi bị cấu hình nhầm làm pool tìm kiếm.
    let app = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&format!("postgres://community_app@{hp}/{name}"))
        .await
        .unwrap();
    assert!(
        store::Db::new(app.clone())
            .with_search_pool(app)
            .assert_search_role_safe()
            .await
            .is_err()
    );
    let su = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect(&format!("postgres://postgres@{hp}/{name}"))
        .await
        .unwrap();
    assert!(
        store::Db::new(su.clone())
            .with_search_pool(su)
            .assert_search_role_safe()
            .await
            .is_err(),
        "superuser bị từ chối"
    );
}

#[tokio::test]
async fn overload_returns_503_not_500_and_recovers() {
    let Some(w) = world().await else { return };
    // Chiếm hết kết nối của pool tìm kiếm ⇒ truy vấn chờ quá hạn (300 ms) ⇒ 503, KHÔNG phải 500 hay treo.
    let mut held = vec![];
    for _ in 0..5 {
        held.push(w.e.search.acquire().await.unwrap());
    }
    let t0 = std::time::Instant::now();
    let (st, body) = s(&w, &w.a, "kiểm toán", Some(w.x)).await;
    assert_eq!(st, StatusCode::SERVICE_UNAVAILABLE, "{body}");
    assert!(
        t0.elapsed() < std::time::Duration::from_secs(3),
        "phải trả lời nhanh, không xếp hàng tới 30 s"
    );
    // Các đường không dùng pool tìm kiếm vẫn chạy bình thường khi tìm kiếm quá tải.
    let (st, _) = call(
        &w.e.app,
        "GET",
        &format!("/api/questions/{}", w.q1),
        Some(&w.a),
        None,
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    drop(held);
    let (st, body) = s(&w, &w.a, "kiểm toán", Some(w.x)).await;
    assert_eq!(st, StatusCode::OK, "hồi phục sau khi hết quá tải: {body}");
}

#[tokio::test]
async fn statement_timeout_maps_to_503() {
    let Some(w) = world().await else { return };
    // Truy vấn vượt statement_timeout (SQLSTATE 57014) phải thành 503. Dùng pool riêng có timeout 20 ms.
    let hp = std::env::var("TEST_HOST_PORT").unwrap();
    let name: String = sqlx::query_scalar("SELECT current_database()")
        .fetch_one(&w.e.seeder)
        .await
        .unwrap();
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_with(
            format!("postgres://community_search@{hp}/{name}")
                .parse::<sqlx::postgres::PgConnectOptions>()
                .unwrap()
                .options([("statement_timeout", "20")]),
        )
        .await
        .unwrap();
    let err = sqlx::query("SELECT pg_sleep(1)")
        .execute(&pool)
        .await
        .unwrap_err();
    let app_err: community_api::error::AppError = err.into();
    assert!(
        matches!(app_err, community_api::error::AppError::Unavailable),
        "{app_err:?}"
    );
}
