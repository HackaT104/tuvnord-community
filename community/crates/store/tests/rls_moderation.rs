#![allow(clippy::unwrap_used, clippy::expect_used)]
//! RLS cho review_items, flags, modlog, user_sanctions (migration 0005) qua role `community_app` thật.
//! Mỗi khẳng định "bị chặn" đi kèm đối chứng dương (cùng câu SQL do người có quyền chạy phải thành công).
use sqlx::{Executor, PgPool, postgres::PgPoolOptions};
use store::Db;
use uuid::Uuid;

struct W {
    app: Db,
    seeder: PgPool,
    admin: PgPool,
    dbname: String,
    ca: Uuid,
    cb: Uuid,
    member: Uuid,
    member2: Uuid,
    ro: Uuid,
    modr: Uuid,
    romod: Uuid,
    mod_b: Uuid,
    outsider: Uuid,
    victim: Uuid,
    item: i64,
    q: Uuid,
}

async fn world() -> Option<W> {
    let admin_url = std::env::var("TEST_ADMIN_URL").ok()?;
    let hp = std::env::var("TEST_HOST_PORT").ok()?;
    let admin = PgPoolOptions::new()
        .max_connections(1)
        .connect(&admin_url)
        .await
        .unwrap();
    let dbname = format!("rls9_{}", Uuid::now_v7().simple());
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
    let [
        ca,
        cb,
        member,
        member2,
        ro,
        modr,
        romod,
        mod_b,
        outsider,
        victim,
        q,
    ] = std::array::from_fn(|_| Uuid::now_v7());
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
    for u in [member, member2, ro, modr, romod, mod_b, outsider, victim] {
        sqlx::query("INSERT INTO users(id,lms_user_id,display_name,role_cache) VALUES ($1,gen_random_uuid(),'u','learner')").bind(u).execute(&seeder).await.unwrap();
    }
    for (c, u, role, acc) in [
        (ca, member, "member", "full"),
        (ca, member2, "member", "full"),
        (ca, ro, "member", "readonly"),
        (ca, modr, "moderator", "full"),
        (ca, romod, "moderator", "readonly"),
        (ca, victim, "member", "full"),
        (cb, mod_b, "moderator", "full"),
    ] {
        sqlx::query("INSERT INTO memberships(community_id,user_id,role,source,access) VALUES ($1,$2,$3,'manual',$4)").bind(c).bind(u).bind(role).bind(acc).execute(&seeder).await.unwrap();
    }
    seeder.execute(format!("INSERT INTO questions(id,community_id,author_id,title,body_md,body_html) VALUES ('{q}','{ca}','{victim}','Câu hỏi seed','n','x')").as_str()).await.unwrap();
    let item: i64 = sqlx::query_scalar("INSERT INTO review_items(community_id,kind,target_kind,target_id,flag_count) VALUES ($1,'flag','question',$2,1) RETURNING id").bind(ca).bind(q).fetch_one(&seeder).await.unwrap();
    sqlx::query("INSERT INTO flags(review_item_id,reporter_id,reason,snapshot_text) VALUES ($1,$2,'spam','snap')").bind(item).bind(member).execute(&seeder).await.unwrap();
    sqlx::query("INSERT INTO modlog(community_id,actor_id,kind,target_kind,target_id,reason) VALUES ($1,$2,'hide','question',$3,'seed')").bind(ca).bind(modr).bind(q.to_string()).execute(&seeder).await.unwrap();
    sqlx::query("INSERT INTO user_sanctions(user_id,community_id,kind,reason,created_by) VALUES ($1,$2,'silence','seed',$3)").bind(victim).bind(ca).bind(modr).execute(&seeder).await.unwrap();
    Some(W {
        app,
        seeder,
        admin,
        dbname,
        ca,
        cb,
        member,
        member2,
        ro,
        modr,
        romod,
        mod_b,
        outsider,
        victim,
        item,
        q,
    })
}

async fn drop_world(w: W) {
    w.app.pool().close().await;
    w.seeder.close().await;
    w.admin
        .execute(format!("DROP DATABASE {} WITH (FORCE)", w.dbname).as_str())
        .await
        .unwrap();
}

async fn count(w: &W, user: Uuid, sql: &str) -> i64 {
    let mut tx = w.app.begin_as(user).await.unwrap();
    let n: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM ({sql}) s"))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.rollback().await.unwrap();
    n
}
/// Số dòng bị ảnh hưởng bởi câu ghi; `Err` nếu bị policy từ chối. Luôn rollback.
async fn write(w: &W, user: Uuid, sql: &str) -> Result<u64, ()> {
    let mut tx = w.app.begin_as(user).await.unwrap();
    let r = sqlx::query(sql)
        .execute(&mut *tx)
        .await
        .map(|r| r.rows_affected())
        .map_err(|_| ());
    let _ = tx.rollback().await;
    r
}

#[tokio::test]
async fn moderation_tables_are_isolated_by_rls() {
    let Some(w) = world().await else {
        eprintln!("SKIPPED: thiếu TEST_ADMIN_URL/TEST_HOST_PORT");
        return;
    };
    // --- Đọc: chỉ staff của đúng community ---
    for (tbl, sql) in [
        ("review_items", "SELECT id FROM review_items"),
        ("flags", "SELECT id FROM flags"),
        ("modlog", "SELECT id FROM modlog"),
    ] {
        assert_eq!(count(&w, w.modr, sql).await, 1, "{tbl}: moderator A thấy");
        assert_eq!(
            count(&w, w.romod, sql).await,
            1,
            "{tbl}: moderator chỉ-đọc vẫn thấy hàng đợi/nhật ký"
        );
        for (who, u) in [
            ("member", w.member),
            ("member2", w.member2),
            ("readonly", w.ro),
            ("outsider", w.outsider),
            ("mod của community B", w.mod_b),
            ("victim", w.victim),
        ] {
            assert_eq!(count(&w, u, sql).await, 0, "{tbl}: {who} không được thấy");
        }
    }
    // Người báo cáo KHÔNG đọc được chính báo cáo của mình (danh tính/lý do chỉ staff).
    assert_eq!(
        count(
            &w,
            w.member,
            "SELECT id FROM flags WHERE reporter_id = app_user_id()"
        )
        .await,
        0
    );
    // Không có người dùng ⇒ fail closed.
    let mut tx = w.app.begin_anonymous().await.unwrap();
    for t in ["review_items", "flags", "modlog", "user_sanctions"] {
        let n: i64 = sqlx::query_scalar(&format!("SELECT count(*) FROM {t}"))
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(n, 0, "{t}: ẩn danh thấy 0 dòng");
    }
    tx.rollback().await.unwrap();

    // --- user_sanctions: người bị phạt thấy án của mình; staff thấy; người khác thì không ---
    let s = "SELECT id FROM user_sanctions";
    assert_eq!(count(&w, w.victim, s).await, 1, "chính người bị phạt thấy");
    assert_eq!(count(&w, w.modr, s).await, 1);
    for u in [w.member, w.ro, w.outsider, w.mod_b] {
        assert_eq!(count(&w, u, s).await, 0);
    }

    // --- Ghi trực tiếp vào flags/review_items bởi thành viên thường bị từ chối; staff UPDATE được ---
    let ins_flag = format!(
        "INSERT INTO flags(review_item_id,reporter_id,reason,snapshot_text) VALUES ({},'{}','x','y')",
        w.item, w.member2
    );
    assert!(
        write(&w, w.member2, &ins_flag).await.is_err(),
        "member không INSERT flags trực tiếp"
    );
    assert!(
        write(&w, w.modr, &ins_flag).await.is_err(),
        "ngay cả staff cũng không INSERT flags trực tiếp (chỉ flag_submit)"
    );
    let upd = format!(
        "UPDATE review_items SET status='dismissed' WHERE id={}",
        w.item
    );
    assert_eq!(
        write(&w, w.member, &upd).await,
        Ok(0),
        "member UPDATE ⇒ 0 dòng (không thấy)"
    );
    assert_eq!(
        write(&w, w.romod, &upd).await,
        Ok(0),
        "moderator chỉ-đọc không resolve được"
    );
    assert_eq!(write(&w, w.mod_b, &upd).await, Ok(0), "mod community khác");
    assert_eq!(
        write(&w, w.modr, &upd).await,
        Ok(1),
        "đối chứng dương: moderator A resolve được"
    );
    let del = format!("DELETE FROM review_items WHERE id={}", w.item);
    assert_eq!(
        write(&w, w.modr, &del).await,
        Ok(0),
        "không có policy DELETE ⇒ không ai xóa được"
    );

    // --- modlog: ghi hợp lệ / giả mạo actor / sai community / chỉ-đọc ---
    let ml = |actor: &str, c: Uuid| {
        format!(
            "INSERT INTO modlog(community_id,actor_id,kind,target_kind,target_id,reason) VALUES ('{c}',{actor},'hide','question','x','r')"
        )
    };
    assert_eq!(
        write(&w, w.modr, &ml(&format!("'{}'", w.modr), w.ca)).await,
        Ok(1),
        "đối chứng dương"
    );
    assert_eq!(
        write(&w, w.member, &ml("NULL", w.ca)).await,
        Ok(1),
        "hệ thống (actor NULL) ghi được khi tự ẩn"
    );
    assert!(
        write(&w, w.member, &ml(&format!("'{}'", w.modr), w.ca))
            .await
            .is_err(),
        "không giả mạo actor là người khác"
    );
    assert!(
        write(&w, w.modr, &ml(&format!("'{}'", w.modr), w.cb))
            .await
            .is_err(),
        "không ghi vào community khác"
    );
    assert!(
        write(&w, w.romod, &ml(&format!("'{}'", w.romod), w.ca))
            .await
            .is_err(),
        "chỉ-đọc không ghi modlog"
    );
    assert_eq!(
        write(&w, w.modr, "UPDATE modlog SET reason='sửa'").await,
        Ok(0),
        "modlog không có policy UPDATE ⇒ bất biến với app"
    );
    assert_eq!(
        write(&w, w.modr, "DELETE FROM modlog").await,
        Ok(0),
        "…và không xóa được"
    );

    // --- user_sanctions: chỉ staff ghi được, đúng community ---
    let sa = |c: Uuid| {
        format!(
            "INSERT INTO user_sanctions(user_id,community_id,kind,reason,created_by) VALUES ('{}','{c}','suspend','r','{}')",
            w.victim, w.modr
        )
    };
    assert_eq!(write(&w, w.modr, &sa(w.ca)).await, Ok(1), "đối chứng dương");
    assert!(
        write(&w, w.member, &sa(w.ca)).await.is_err(),
        "member tự tạo án"
    );
    assert!(
        write(&w, w.romod, &sa(w.ca)).await.is_err(),
        "moderator chỉ-đọc"
    );
    assert!(
        write(&w, w.mod_b, &sa(w.ca)).await.is_err(),
        "mod community khác"
    );
    assert!(
        write(&w, w.modr, &sa(w.cb)).await.is_err(),
        "mod A không phạt trong B"
    );
    assert!(write(&w, w.modr, &format!("INSERT INTO user_sanctions(user_id,community_id,kind,reason,created_by) VALUES ('{}',NULL,'suspend','r','{}')", w.victim, w.modr)).await.is_err(), "án toàn hệ thống: chỉ worker");
    assert_eq!(
        write(&w, w.victim, "UPDATE user_sanctions SET revoked_at = now()").await,
        Ok(0),
        "người bị phạt không tự gỡ án"
    );
    assert_eq!(
        write(&w, w.modr, "UPDATE user_sanctions SET revoked_at = now()").await,
        Ok(1),
        "đối chứng dương: staff thu hồi"
    );

    // --- flag_submit: đường hẹp duy nhất cho người báo cáo ---
    let call = |kind_q: Uuid| {
        format!(
            "SELECT flag_submit('{}','question','{kind_q}','lý do','snap')",
            w.ca
        )
    };
    let one = |u: Uuid, sql: String| {
        let app = &w.app;
        async move {
            let mut tx = app.begin_as(u).await.unwrap();
            let r: Result<i32, _> = sqlx::query_scalar(&sql).fetch_one(&mut *tx).await;
            let _ = tx.rollback().await;
            r.map_err(|_| ())
        }
    };
    assert_eq!(
        one(w.member2, call(w.q)).await,
        Ok(2),
        "member ghi được báo cáo thứ 2 vào review item đang mở"
    );
    assert!(one(w.ro, call(w.q)).await.is_err(), "chỉ-đọc không báo cáo");
    assert!(
        one(w.outsider, call(w.q)).await.is_err(),
        "người ngoài không báo cáo"
    );
    assert!(
        one(w.mod_b, call(w.q)).await.is_err(),
        "mod community khác không báo cáo"
    );
    // Báo cáo ghi dưới danh nghĩa CHÍNH người gọi (không có tham số reporter ⇒ không giả mạo được).
    let mut tx = w.app.begin_as(w.member2).await.unwrap();
    sqlx::query_scalar::<_, i32>(&call(w.q))
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
    let rep: Vec<Uuid> = sqlx::query_scalar("SELECT reporter_id FROM flags WHERE reason='lý do'")
        .fetch_all(&w.seeder)
        .await
        .unwrap();
    assert_eq!(rep, vec![w.member2]);
    // Gọi lại ⇒ idempotent (vẫn 2, không phải 3).
    assert_eq!(one(w.member2, call(w.q)).await, Ok(2));
    drop_world(w).await;
}
