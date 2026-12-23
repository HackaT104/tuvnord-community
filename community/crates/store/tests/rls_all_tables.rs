#![allow(clippy::unwrap_used, clippy::expect_used)]
//! RLS trên cả 7 bảng có policy: đọc, ghi, sửa, xóa; có đối chứng dương để chắc SQL thử là hợp lệ.
use sqlx::{Executor, PgPool, postgres::PgPoolOptions};
use store::Db;
use uuid::Uuid;

const TABLES: [&str; 7] = [
    "questions",
    "answers",
    "comments",
    "topics",
    "posts",
    "chat_topics",
    "chat_messages",
];

struct World {
    seeder: PgPool,
    app: Db,
    dbname: String,
    admin: PgPool,
    ca: Uuid,
    cb: Uuid,
    a_full: Uuid,
    a_readonly: Uuid,
    b: Uuid,
    outsider: Uuid,
    // id cha của community A dùng cho INSERT thử
    qa: Uuid,
    cat_a: Uuid,
    topic_a: Uuid,
    chat_topic_a: Uuid,
    channel_a: Uuid,
}

async fn world() -> Option<World> {
    let admin_url = std::env::var("TEST_ADMIN_URL").ok()?;
    let hp = std::env::var("TEST_HOST_PORT").ok()?;
    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect(&admin_url)
        .await
        .unwrap();
    let dbname = format!("rls7_{}", Uuid::now_v7().simple());
    admin
        .execute(format!("CREATE DATABASE {dbname} OWNER community_owner").as_str())
        .await
        .unwrap();
    let owner = PgPoolOptions::new()
        .max_connections(1)
        .connect(&format!("postgres://community_owner@{hp}/{dbname}"))
        .await
        .unwrap();
    sqlx::migrate!("../../migrations")
        .run(&owner)
        .await
        .unwrap();
    owner
        .execute(include_str!("../../../deploy/db/grants.sql"))
        .await
        .unwrap();
    let seeder = PgPoolOptions::new()
        .max_connections(2)
        .connect(&format!("postgres://postgres@{hp}/{dbname}"))
        .await
        .unwrap();
    let app = Db::new(
        PgPoolOptions::new()
            .max_connections(4)
            .connect(&format!("postgres://community_app@{hp}/{dbname}"))
            .await
            .unwrap(),
    );
    let [ca, cb, a_full, a_readonly, b, outsider] = std::array::from_fn(|_| Uuid::now_v7());
    for (c, s) in [(ca, "a"), (cb, "b")] {
        sqlx::query(
            "INSERT INTO communities(id,kind,lms_ref,slug,name) VALUES ($1,'course',$2,$2,$2)",
        )
        .bind(c)
        .bind(s)
        .execute(&seeder)
        .await
        .unwrap();
    }
    for u in [a_full, a_readonly, b, outsider] {
        sqlx::query("INSERT INTO users(id,lms_user_id,display_name,role_cache) VALUES ($1,gen_random_uuid(),'u','learner')").bind(u).execute(&seeder).await.unwrap();
    }
    for (c, u, acc) in [
        (ca, a_full, "full"),
        (ca, a_readonly, "readonly"),
        (cb, b, "full"),
    ] {
        sqlx::query("INSERT INTO memberships(community_id,user_id,role,source,access) VALUES ($1,$2,'member','manual',$3)").bind(c).bind(u).bind(acc).execute(&seeder).await.unwrap();
    }
    let mut ids = vec![];
    for (c, author) in [(ca, a_full), (cb, b)] {
        let [q, ans, cm, cat, tp, ps, ch, ct] = std::array::from_fn(|_| Uuid::now_v7());
        let sql = format!(
            "INSERT INTO questions(id,community_id,author_id,title,body_md,body_html) VALUES ('{q}','{c}','{author}','Tiêu đề seed','n','x');
             INSERT INTO answers(id,question_id,community_id,author_id,body_md,body_html) VALUES ('{ans}','{q}','{c}','{author}','trả lời seed','x');
             INSERT INTO comments(id,community_id,question_id,author_id,body) VALUES ('{cm}','{c}','{q}','{author}','bình luận');
             INSERT INTO categories(id,community_id,slug,name) VALUES ('{cat}','{c}','chung','Chung');
             INSERT INTO topics(id,community_id,category_id,author_id,title) VALUES ('{tp}','{c}','{cat}','{author}','Topic seed');
             INSERT INTO posts(id,topic_id,community_id,post_number,author_id,body_md,body_html) VALUES ('{ps}','{tp}','{c}',1,'{author}','post seed','x');
             UPDATE channels SET id='{ch}' WHERE community_id='{c}'; -- #chung do trigger của migration 0006 tạo
             INSERT INTO chat_topics(id,channel_id,community_id,title,created_by) VALUES ('{ct}','{ch}','{c}','Chat seed','{author}');
             INSERT INTO chat_messages(uid,topic_id,channel_id,community_id,author_id,body_md,body_html) VALUES (gen_random_uuid(),'{ct}','{ch}','{c}','{author}','tin nhắn','x');"
        );
        seeder.execute(sql.as_str()).await.unwrap();
        ids.push((q, cat, tp, ct, ch));
    }
    let (qa, cat_a, topic_a, chat_topic_a, channel_a) = ids[0];
    Some(World {
        seeder,
        app,
        dbname,
        admin,
        ca,
        cb,
        a_full,
        a_readonly,
        b,
        outsider,
        qa,
        cat_a,
        topic_a,
        chat_topic_a,
        channel_a,
    })
}

async fn count(w: &World, user: Option<Uuid>, table: &str) -> i64 {
    let mut tx = match user {
        Some(u) => w.app.begin_as(u).await.unwrap(),
        None => w.app.begin_anonymous().await.unwrap(),
    };
    let n = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    n
}

fn insert_sql(w: &World, table: &str, author: Uuid) -> String {
    let (c, id) = (w.ca, Uuid::now_v7());
    match table {
        "questions" => format!(
            "INSERT INTO questions(id,community_id,author_id,title,body_md,body_html) VALUES ('{id}','{c}','{author}','Tiêu đề chèn thử','n','x')"
        ),
        "answers" => format!(
            "INSERT INTO answers(id,question_id,community_id,author_id,body_md,body_html) VALUES ('{id}','{}','{c}','{author}','trả lời chèn','x')",
            w.qa
        ),
        "comments" => format!(
            "INSERT INTO comments(id,community_id,question_id,author_id,body) VALUES ('{id}','{c}','{}','{author}','bình luận chèn')",
            w.qa
        ),
        "topics" => format!(
            "INSERT INTO topics(id,community_id,category_id,author_id,title) VALUES ('{id}','{c}','{}','{author}','Topic chèn thử')",
            w.cat_a
        ),
        "posts" => format!(
            "INSERT INTO posts(id,topic_id,community_id,post_number,author_id,body_md,body_html) VALUES ('{id}','{}','{c}',99,'{author}','post chèn','x')",
            w.topic_a
        ),
        "chat_topics" => format!(
            "INSERT INTO chat_topics(id,channel_id,community_id,title,created_by) VALUES ('{id}','{}','{c}','Chat chèn','{author}')",
            w.channel_a
        ),
        "chat_messages" => format!(
            "INSERT INTO chat_messages(uid,topic_id,channel_id,community_id,author_id,body_md,body_html) VALUES (gen_random_uuid(),'{}','{}','{c}','{author}','tin chèn','x')",
            w.chat_topic_a, w.channel_a
        ),
        _ => unreachable!(),
    }
}

async fn try_exec(w: &World, user: Uuid, sql: &str) -> Result<u64, sqlx::Error> {
    let mut tx = w.app.begin_as(user).await.unwrap();
    let r = sqlx::query(sql)
        .execute(&mut *tx)
        .await
        .map(|r| r.rows_affected());
    if r.is_ok() {
        tx.rollback().await.unwrap(); // không lưu thay đổi
    }
    r
}

#[tokio::test]
async fn rls_covers_all_seven_tables() {
    let Some(w) = world().await else {
        eprintln!("SKIPPED rls 7 tables: env not set");
        return;
    };
    for t in TABLES {
        assert_eq!(
            count(&w, Some(w.a_full), t).await,
            1,
            "{t}: A_full phải thấy đúng 1 dòng"
        );
        assert_eq!(
            count(&w, Some(w.a_readonly), t).await,
            1,
            "{t}: readonly vẫn thấy"
        );
        assert_eq!(
            count(&w, Some(w.b), t).await,
            1,
            "{t}: B chỉ thấy community B"
        );
        assert_eq!(
            count(&w, Some(w.outsider), t).await,
            0,
            "{t}: người ngoài thấy 0"
        );
        assert_eq!(
            count(&w, None, t).await,
            0,
            "{t}: không user ⇒ 0 (fail closed)"
        );

        // Đối chứng dương: thành viên full của A chèn được (SQL hợp lệ).
        let ok = try_exec(&w, w.a_full, &insert_sql(&w, t, w.a_full)).await;
        assert!(ok.is_ok(), "{t}: A_full phải chèn được: {ok:?}");
        // Chặn: B (community khác), readonly và người ngoài đều không chèn được vào A.
        for (who, name) in [
            (w.b, "B"),
            (w.a_readonly, "readonly"),
            (w.outsider, "outsider"),
        ] {
            let r = try_exec(&w, who, &insert_sql(&w, t, who)).await;
            let err = r.expect_err(&format!("{t}: {name} không được chèn vào community A"));
            assert_eq!(
                err.as_database_error().and_then(|e| e.code()).as_deref(),
                Some("42501"),
                "{t}/{name}: {err}"
            );
        }
        // UPDATE/DELETE hàng của A bởi B/readonly/outsider: 0 dòng bị ảnh hưởng.
        for who in [w.b, w.a_readonly, w.outsider] {
            let upd = try_exec(
                &w,
                who,
                &format!(
                    "UPDATE {t} SET community_id = community_id WHERE community_id = '{}'",
                    w.ca
                ),
            )
            .await
            .unwrap();
            assert_eq!(upd, 0, "{t}: UPDATE chéo phải 0 dòng");
            let del = try_exec(
                &w,
                who,
                &format!("DELETE FROM {t} WHERE community_id = '{}'", w.ca),
            )
            .await
            .unwrap();
            assert_eq!(del, 0, "{t}: DELETE chéo phải 0 dòng");
        }
        // Đối chứng dương cho UPDATE: A_full sửa được hàng của mình.
        let upd = try_exec(
            &w,
            w.a_full,
            &format!(
                "UPDATE {t} SET community_id = community_id WHERE community_id = '{}'",
                w.ca
            ),
        )
        .await
        .unwrap();
        assert!(upd >= 1, "{t}: A_full phải sửa được");
    }
    // Không có gì bị ghi thật (mọi thao tác đều rollback).
    for t in TABLES {
        let n: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {t}"))
            .fetch_one(&w.seeder)
            .await
            .unwrap();
        assert_eq!(n, 2, "{t}: chỉ còn 2 dòng seed");
    }
    let _ = (w.ca, w.cb);
    let World {
        seeder,
        app,
        dbname,
        admin,
        ..
    } = w;
    drop(seeder);
    drop(app);
    admin
        .execute(format!("DROP DATABASE {dbname} WITH (FORCE)").as_str())
        .await
        .unwrap();
}
