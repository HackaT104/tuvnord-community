#![allow(clippy::unwrap_used, clippy::expect_used)]
//! RLS cho các bảng chat (migration 0006) qua role `community_app` thật. Mỗi khẳng định "bị chặn" có đối chứng dương.
use sqlx::{Executor, PgPool, postgres::PgPoolOptions};
use store::Db;
use uuid::Uuid;

/// Chạy một câu lệnh dưới danh nghĩa `u` rồi rollback. Ok(số hàng) hoặc Err (vi phạm RLS/ràng buộc).
async fn run(db: &Db, u: Uuid, sql: &str) -> Result<u64, String> {
    let mut tx = db.begin_as(u).await.unwrap();
    let r = sqlx::query(sql).execute(&mut *tx).await;
    tx.rollback().await.unwrap();
    r.map(|x| x.rows_affected()).map_err(|e| e.to_string())
}
async fn count(db: &Db, u: Uuid, table: &str) -> i64 {
    let mut tx = db.begin_as(u).await.unwrap();
    let n = sqlx::query_scalar(&format!("SELECT count(*) FROM {table}"))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    n
}
fn denied(r: &Result<u64, String>) -> bool {
    matches!(r, Err(e) if e.contains("row-level security"))
}

#[tokio::test]
async fn chat_tables_are_isolated() {
    let (Ok(admin_url), Ok(hp)) = (
        std::env::var("TEST_ADMIN_URL"),
        std::env::var("TEST_HOST_PORT"),
    ) else {
        eprintln!("SKIPPED: thiếu TEST_ADMIN_URL/TEST_HOST_PORT");
        return;
    };
    let pool = |url: String, n| async move {
        PgPoolOptions::new()
            .max_connections(n)
            .connect(&url)
            .await
            .unwrap()
    };
    let admin: PgPool = pool(admin_url, 1).await;
    let name = format!("rls9_{}", Uuid::now_v7().simple());
    admin
        .execute(format!("CREATE DATABASE {name} OWNER community_owner").as_str())
        .await
        .unwrap();
    let owner = pool(format!("postgres://community_owner@{hp}/{name}"), 1).await;
    sqlx::migrate!("../../migrations")
        .run(&owner)
        .await
        .unwrap();
    owner
        .execute(include_str!("../../../deploy/db/grants.sql"))
        .await
        .unwrap();
    let seeder = pool(format!("postgres://postgres@{hp}/{name}"), 1).await;
    let app = Db::new(pool(format!("postgres://community_app@{hp}/{name}"), 2).await);

    // a: thành viên A; a2: thành viên A + thành viên kênh private; ro: chỉ-đọc; mo: moderator; ad: admin; b: admin của B.
    let ids: [Uuid; 6] = std::array::from_fn(|_| Uuid::now_v7());
    let [a, a2, ro, mo, ad, b] = ids;
    let [ca, cb, pubc, priv_c, bc, tp, tpriv, tb] = std::array::from_fn(|_| Uuid::now_v7());
    let mut sql = String::new();
    for u in ids {
        sql += &format!(
            "INSERT INTO users(id,lms_user_id,display_name,role_cache) VALUES ('{u}',gen_random_uuid(),'u','learner');"
        );
    }
    for (c, s) in [(ca, "a"), (cb, "b")] {
        sql += &format!(
            "INSERT INTO communities(id,kind,lms_ref,slug,name) VALUES ('{c}','course','{s}','{s}','{s}');"
        );
    }
    for (c, u, r, x) in [
        (ca, a, "member", "full"),
        (ca, a2, "member", "full"),
        (ca, ro, "member", "readonly"),
        (ca, mo, "moderator", "full"),
        (ca, ad, "admin", "full"),
        (cb, b, "admin", "full"),
    ] {
        sql += &format!(
            "INSERT INTO memberships(community_id,user_id,role,source,access) VALUES ('{c}','{u}','{r}','manual','{x}');"
        );
    }
    sql += "DELETE FROM channels;"; // bỏ #chung tự tạo cho dễ đếm
    for (ch, c, p) in [(pubc, ca, false), (priv_c, ca, true), (bc, cb, false)] {
        sql += &format!(
            "INSERT INTO channels(id,community_id,slug,name,is_private) VALUES ('{ch}','{c}','k{}','k',{p});",
            ch.simple()
        );
        sql = sql.replace(&format!("k{}", ch.simple()), if p { "kin" } else { "mo" });
    }
    sql += &format!("INSERT INTO channel_members VALUES ('{priv_c}','{a2}');");
    for (t, ch, c, u) in [(tp, pubc, ca, a), (tpriv, priv_c, ca, a2), (tb, bc, cb, b)] {
        sql += &format!("INSERT INTO chat_topics(id,channel_id,community_id,title,created_by) VALUES ('{t}','{ch}','{c}','t','{u}');
            INSERT INTO chat_messages(uid,topic_id,channel_id,community_id,author_id,body_md,body_html) VALUES (gen_random_uuid(),'{t}','{ch}','{c}','{u}','x','x');
            INSERT INTO chat_reactions SELECT id,'{u}','like' FROM chat_messages WHERE topic_id='{t}';
            INSERT INTO chat_read_cursors(user_id,topic_id) VALUES ('{u}','{t}');
            INSERT INTO chat_channel_prefs(user_id,channel_id) VALUES ('{u}','{ch}');");
    }
    seeder.execute(sql.as_str()).await.unwrap();

    // ĐỌC. Cột: channels, topics, messages, reactions = số kênh thấy được; cursors, prefs, members = chỉ của mình.
    for (who, u, vis, own, mem) in [
        ("a", a, 1, 1, 0),
        ("a2", a2, 2, 1, 1),
        ("ro", ro, 1, 0, 0),
        ("mod", mo, 2, 0, 0),
        ("admin", ad, 2, 0, 0),
        ("b", b, 1, 1, 0),
        ("lạ", Uuid::now_v7(), 0, 0, 0),
    ] {
        for t in ["channels", "chat_topics", "chat_messages", "chat_reactions"] {
            assert_eq!(count(&app, u, t).await, vis, "{who} {t}");
        }
        assert_eq!(
            count(&app, u, "chat_read_cursors").await,
            own,
            "{who} cursors"
        );
        assert_eq!(
            count(&app, u, "chat_channel_prefs").await,
            own,
            "{who} prefs"
        );
        assert_eq!(
            count(&app, u, "channel_members").await,
            mem,
            "{who} members"
        );
    }
    // Đúng kênh, không chỉ đúng số lượng.
    assert_eq!(
        run(
            &app,
            a,
            &format!("SELECT 1 FROM chat_messages WHERE topic_id IN ('{tb}','{tpriv}')")
        )
        .await,
        Ok(0)
    );
    assert_eq!(
        run(
            &app,
            b,
            &format!("SELECT 1 FROM chat_messages WHERE topic_id = '{tb}'")
        )
        .await,
        Ok(1)
    );

    // GHI channels: chỉ admin của đúng community.
    let ch_ins = |c: Uuid| {
        format!(
            "INSERT INTO channels(id,community_id,slug,name) VALUES (gen_random_uuid(),'{c}','moi','m')"
        )
    };
    assert_eq!(run(&app, ad, &ch_ins(ca)).await, Ok(1));
    for (u, c) in [(ad, cb), (mo, ca), (a, ca), (ro, ca), (b, ca)] {
        assert!(denied(&run(&app, u, &ch_ins(c)).await), "{u} {c}");
    }
    let ch_up = format!("UPDATE channels SET name='z' WHERE id='{pubc}'");
    assert_eq!(run(&app, ad, &ch_up).await, Ok(1));
    for u in [mo, a, b] {
        assert_eq!(run(&app, u, &ch_up).await, Ok(0));
    }
    // Không chuyển kênh sang community khác, không xóa.
    assert!(
        run(
            &app,
            ad,
            &format!("UPDATE channels SET community_id='{cb}' WHERE id='{pubc}'")
        )
        .await
        .is_err()
    );
    assert_eq!(run(&app, ad, "DELETE FROM channels").await, Ok(0));
    // Không ai tự thêm mình vào kênh private (đúng lỗ hổng phát hiện ở T0), kể cả admin.
    for u in [a, ro, b, ad] {
        assert!(denied(
            &run(
                &app,
                u,
                &format!("INSERT INTO channel_members VALUES ('{priv_c}','{u}')")
            )
            .await
        ));
    }

    // GHI topic/tin nhắn.
    let msg = |t: Uuid, ch: Uuid, c: Uuid, by: Uuid| {
        format!(
            "INSERT INTO chat_messages(uid,topic_id,channel_id,community_id,author_id,body_md,body_html) VALUES (gen_random_uuid(),'{t}','{ch}','{c}','{by}','y','y')"
        )
    };
    assert_eq!(run(&app, a, &msg(tp, pubc, ca, a)).await, Ok(1));
    assert_eq!(run(&app, a2, &msg(tpriv, priv_c, ca, a2)).await, Ok(1));
    for (why, u, q) in [
        ("kênh private", a, msg(tpriv, priv_c, ca, a)),
        ("community khác", a, msg(tb, bc, cb, a)),
        ("chỉ-đọc", ro, msg(tp, pubc, ca, ro)),
        ("giả tác giả", a, msg(tp, pubc, ca, a2)),
    ] {
        assert!(denied(&run(&app, u, &q).await), "{why}");
    }
    // Khai man kênh để lách policy: FK kép chặn.
    assert!(
        run(&app, a, &msg(tpriv, pubc, ca, a))
            .await
            .unwrap_err()
            .contains("foreign key")
    );
    let top = |ch: Uuid, c: Uuid, by: Uuid| {
        format!(
            "INSERT INTO chat_topics(id,channel_id,community_id,title,created_by) VALUES (gen_random_uuid(),'{ch}','{c}','t','{by}')"
        )
    };
    assert_eq!(run(&app, a, &top(pubc, ca, a)).await, Ok(1));
    for (u, q) in [
        (a, top(priv_c, ca, a)),
        (a, top(bc, cb, a)),
        (ro, top(pubc, ca, ro)),
        (a, top(pubc, ca, a2)),
    ] {
        assert!(denied(&run(&app, u, &q).await));
    }
    for t in ["chat_messages SET body_md='z'", "chat_topics SET title='z'"] {
        assert_eq!(
            run(&app, a, &format!("UPDATE {t}")).await,
            Ok(1),
            "chỉ kênh công khai của mình"
        );
        assert_eq!(run(&app, ro, &format!("UPDATE {t}")).await, Ok(0));
        let tbl = t.split(' ').next().unwrap();
        assert_eq!(run(&app, ad, &format!("DELETE FROM {tbl}")).await, Ok(0));
    }

    // Reaction, con trỏ, tắt tiếng: chỉ của chính mình và chỉ trên thứ mình thấy.
    let mid = |t: Uuid| {
        let s = seeder.clone();
        async move {
            sqlx::query_scalar::<_, i64>("SELECT id FROM chat_messages WHERE topic_id=$1")
                .bind(t)
                .fetch_one(&s)
                .await
                .unwrap()
        }
    };
    let (m1, mb) = (mid(tp).await, mid(tb).await);
    let re = |m: i64, u: Uuid| format!("INSERT INTO chat_reactions VALUES ({m},'{u}','love')");
    assert_eq!(run(&app, a2, &re(m1, a2)).await, Ok(1));
    for (u, q) in [(a2, re(mb, a2)), (a2, re(m1, a)), (ro, re(m1, ro))] {
        assert!(denied(&run(&app, u, &q).await), "{q}");
    }
    assert_eq!(run(&app, a, "DELETE FROM chat_reactions").await, Ok(1));
    assert_eq!(run(&app, mo, "DELETE FROM chat_reactions").await, Ok(0));
    let cu = |t: Uuid, u: Uuid| {
        format!("INSERT INTO chat_read_cursors(user_id,topic_id) VALUES ('{u}','{t}')")
    };
    assert_eq!(run(&app, ro, &cu(tp, ro)).await, Ok(1));
    for (u, q) in [(ro, cu(tb, ro)), (ro, cu(tpriv, ro)), (ro, cu(tp, mo))] {
        assert!(denied(&run(&app, u, &q).await), "{q}");
    }
    assert_eq!(
        run(&app, a, "UPDATE chat_read_cursors SET muted = true").await,
        Ok(1),
        "chỉ hàng của mình"
    );
    let pf = |c: Uuid, u: Uuid| {
        format!("INSERT INTO chat_channel_prefs(user_id,channel_id) VALUES ('{u}','{c}')")
    };
    assert_eq!(run(&app, ro, &pf(pubc, ro)).await, Ok(1));
    for (u, q) in [(ro, pf(priv_c, ro)), (ro, pf(bc, ro)), (ro, pf(pubc, mo))] {
        assert!(denied(&run(&app, u, &q).await), "{q}");
    }

    drop((app, seeder, owner));
    let _ = admin
        .execute(format!("DROP DATABASE {name} WITH (FORCE)").as_str())
        .await;
}
