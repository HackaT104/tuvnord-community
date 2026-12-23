#![allow(clippy::unwrap_used, clippy::expect_used)]
//! Đo độ trễ tìm kiếm qua HTTP (in-process, gồm xác thực + RLS + FTS). Chạy thủ công:
//! TEST_ADMIN_URL=... TEST_HOST_PORT=... cargo test -p community-api --test search_bench --release -- --ignored --nocapture
mod common;
use axum::{
    Router,
    body::Body,
    http::{Request, StatusCode, header},
};
use common::*;
use community_api::Limits;
use std::time::Instant;

async fn get(app: &Router, uri: &str, p: &Person) -> StatusCode {
    let req = Request::builder()
        .method("GET")
        .uri(uri)
        .header(header::COOKIE, &p.cookie)
        .body(Body::empty())
        .unwrap();
    send(app, req).await.0
}

fn enc(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

async fn measure(app: &Router, name: &str, uri: &str, p: &Person, n: usize) {
    for _ in 0..5 {
        assert_eq!(get(app, uri, p).await, StatusCode::OK);
    }
    let mut ms = vec![];
    for _ in 0..n {
        let t = Instant::now();
        assert_eq!(get(app, uri, p).await, StatusCode::OK);
        ms.push(t.elapsed().as_secs_f64() * 1000.0);
    }
    ms.sort_by(|a, b| a.partial_cmp(b).unwrap());
    println!(
        "BENCH | {name:<46} | p50 {:>7.1} ms | p95 {:>7.1} ms | max {:>7.1} ms | n={n}",
        ms[n / 2],
        ms[n * 95 / 100],
        ms[n - 1]
    );
}

#[tokio::test]
#[ignore = "benchmark thủ công, seed 200k câu hỏi + 200k trả lời + 100k post"]
async fn search_latency_on_real_api() {
    let Some(e) = setup_with(Limits {
        create_content: (1_000_000, 3600),
        login_ip: (1_000_000, 60),
        vote: (1_000_000, 60),
        chat: (1_000_000, 60),
        search: (1_000_000, 60),
        write: (1_000_000, 60),
        upload: (1000, 60),
    })
    .await
    else {
        eprintln!("SKIPPED: env not set");
        return;
    };
    let (x, y) = (
        community(&e.seeder, "bx").await,
        community(&e.seeder, "by").await,
    );
    let u = person(
        &e,
        "Bench User",
        &[(x, "member", "full"), (y, "member", "full")],
    )
    .await;
    let t = Instant::now();
    for c in [x, y] {
        sqlx::query(
            "WITH w AS (SELECT ARRAY['kiểm','toán','nội','bộ','quy','trình','đánh','giá','rủi','ro','tài','sản','thông','tin','chính','sách','an','toàn','bằng','chứng','kế','hoạch','tuân','thủ','đào','tạo','nhân','viên','sự','cố'] AS c),
                  qs AS (SELECT g, gen_random_uuid() AS id FROM generate_series(1, 100000) g)
             INSERT INTO questions(id, community_id, author_id, title, body_md, body_html)
             SELECT id, $1, $2,
                    (SELECT string_agg(w.c[1 + floor(random()*30)::int + 0*i], ' ') FROM generate_series(1,6) i) || ' tn' || (g % 500),
                    (SELECT string_agg(w.c[1 + floor(random()*30)::int + 0*i], ' ') FROM generate_series(1,40) i) || ' thuatngu' || (g % 800),
                    'x'
             FROM qs, w",
        )
        .bind(c)
        .bind(u.id)
        .execute(&e.seeder)
        .await
        .unwrap();
        sqlx::query(
            "WITH w AS (SELECT ARRAY['kiểm','toán','nội','bộ','quy','trình','đánh','giá','rủi','ro','tài','sản','thông','tin','chính','sách','an','toàn','bằng','chứng','kế','hoạch','tuân','thủ','đào','tạo','nhân','viên','sự','cố'] AS c)
             INSERT INTO answers(id, question_id, community_id, author_id, body_md, body_html)
             SELECT gen_random_uuid(), q.id, q.community_id, $2, (SELECT string_agg(w.c[1 + floor(random()*30)::int + 0*i], ' ') FROM generate_series(1,40) i), 'x'
             FROM questions q, w WHERE q.community_id = $1",
        )
        .bind(c)
        .bind(u.id)
        .execute(&e.seeder)
        .await
        .unwrap();
        let cat = uuid::Uuid::now_v7();
        sqlx::query("INSERT INTO categories(id, community_id, slug, name) VALUES ($1,$2,'c','C')")
            .bind(cat)
            .bind(c)
            .execute(&e.seeder)
            .await
            .unwrap();
        sqlx::query(
            "WITH w AS (SELECT ARRAY['kiểm','toán','nội','bộ','quy','trình','đánh','giá','rủi','ro','tài','sản','thông','tin','chính','sách','an','toàn','bằng','chứng','kế','hoạch','tuân','thủ','đào','tạo','nhân','viên','sự','cố'] AS c)
             INSERT INTO topics(id, community_id, category_id, author_id, title, post_count)
             SELECT gen_random_uuid(), $1, $3, $2, (SELECT string_agg(w.c[1 + floor(random()*30)::int + 0*i], ' ') FROM generate_series(1,6) i), 5 FROM generate_series(1, 10000), w",
        )
        .bind(c)
        .bind(u.id)
        .bind(cat)
        .execute(&e.seeder)
        .await
        .unwrap();
        sqlx::query(
            "WITH w AS (SELECT ARRAY['kiểm','toán','nội','bộ','quy','trình','đánh','giá','rủi','ro','tài','sản','thông','tin','chính','sách','an','toàn','bằng','chứng','kế','hoạch','tuân','thủ','đào','tạo','nhân','viên','sự','cố'] AS c)
             INSERT INTO posts(id, topic_id, community_id, post_number, author_id, body_md, body_html)
             SELECT gen_random_uuid(), t.id, t.community_id, n, $2, (SELECT string_agg(w.c[1 + floor(random()*30)::int + 0*i], ' ') FROM generate_series(1,30) i), 'x'
             FROM topics t, generate_series(1,5) n, w WHERE t.community_id = $1",
        )
        .bind(c)
        .bind(u.id)
        .execute(&e.seeder)
        .await
        .unwrap();
    }
    sqlx::query("ANALYZE").execute(&e.seeder).await.unwrap();
    println!(
        "BENCH | seed xong trong {:.1}s: 200k câu hỏi, 200k trả lời, 20k topic, 100k post (2 community)",
        t.elapsed().as_secs_f64()
    );
    let n = 30;
    let s = |q: &str, c: Option<uuid::Uuid>| {
        format!(
            "/api/search?q={}{}",
            enc(q),
            c.map(|c| format!("&community_id={c}")).unwrap_or_default()
        )
    };
    measure(
        &e.app,
        "1 community, từ phổ biến 'kiem toan' (không dấu)",
        &s("kiem toan", Some(x)),
        &u,
        n,
    )
    .await;
    measure(
        &e.app,
        "1 community, từ phổ biến 'kiểm toán' (có dấu)",
        &s("kiểm toán", Some(x)),
        &u,
        n,
    )
    .await;
    measure(
        &e.app,
        "1 community, từ hiếm 'thuatngu123'",
        &s("thuatngu123", Some(x)),
        &u,
        n,
    )
    .await;
    measure(
        &e.app,
        "1 community, 3 từ 'kiem toan thuatngu123'",
        &s("kiem toan thuatngu123", Some(x)),
        &u,
        n,
    )
    .await;
    measure(
        &e.app,
        "toàn cục (2 community), 'kiem toan'",
        &s("kiem toan", None),
        &u,
        n,
    )
    .await;
    measure(
        &e.app,
        "toàn cục (2 community), từ hiếm",
        &s("thuatngu123", None),
        &u,
        n,
    )
    .await;
    measure(
        &e.app,
        "1 community, chỉ bộ lọc 'is:unanswered'",
        &s("is:unanswered", Some(x)),
        &u,
        n,
    )
    .await;
    measure(
        &e.app,
        "gợi ý trùng lặp 'kiem toan noi bo'",
        &format!(
            "/api/communities/{x}/similar-questions?title={}",
            enc("kiem toan noi bo")
        ),
        &u,
        n,
    )
    .await;
    measure(
        &e.app,
        "gợi ý trùng lặp từ hiếm 'tn123'",
        &format!(
            "/api/communities/{x}/similar-questions?title={}",
            enc("kiểm tn123")
        ),
        &u,
        n,
    )
    .await;
}
