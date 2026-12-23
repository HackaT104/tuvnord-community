#![allow(clippy::unwrap_used, clippy::expect_used)]
//! S1: community & membership đồng bộ từ (mock) LMS.
mod common;
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use common::*;
use community_api::lms::{BoxFut, Enrollment, LmsClient, LmsError, LmsIdentity, Organization};
use services::community::{SYNC_LOCK_KEY, SyncPolicy, sync_stale};
use sqlx::PgPool;
use uuid::Uuid;

fn enroll(id: &str, name: &str, role: &str, active: bool) -> Enrollment {
    Enrollment {
        course_id: id.into(),
        course_name: name.into(),
        role: role.into(),
        active,
    }
}

fn learner(name: &str, enrollments: Vec<Enrollment>, org: Option<(&str, &str)>) -> LmsIdentity {
    LmsIdentity {
        lms_user_id: Uuid::now_v7(),
        display_name: name.into(),
        role: "learner".into(),
        is_active: true,
        organization: org.map(|(i, n)| Organization {
            org_id: i.into(),
            name: n.into(),
        }),
        enrollments,
    }
}

async fn communities(e: &Env, cookie: &str) -> Vec<serde_json::Value> {
    let (st, _, body) = send(&e.app, get("/api/communities", Some(cookie))).await;
    assert_eq!(st, StatusCode::OK, "{body}");
    serde_json::from_str(&body).unwrap()
}

fn find<'a>(list: &'a [serde_json::Value], name: &str) -> &'a serde_json::Value {
    list.iter()
        .find(|c| c["name"] == name)
        .unwrap_or_else(|| panic!("không có community {name}: {list:?}"))
}

async fn age_sync(db: &PgPool) {
    sqlx::query("UPDATE users SET last_sync_at = now() - interval '1 hour'")
        .execute(db)
        .await
        .unwrap();
}

fn ask_req(cookie: &str, c: &str) -> Request<Body> {
    Request::builder()
        .method("POST")
        .uri(format!("/api/communities/{c}/questions"))
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::COOKIE, cookie)
        .header("origin", ORIGIN)
        .body(Body::from(
            r#"{"title":"Câu hỏi kiểm tra quyền","body_md":"nội dung"}"#,
        ))
        .unwrap()
}

#[tokio::test]
async fn login_creates_communities_and_roles_from_lms() {
    let Some(e) = setup().await else {
        eprintln!("SKIPPED community tests: env not set");
        return;
    };
    let id = learner(
        "Nguyễn Văn An",
        vec![
            enroll("ISO27001-A", "ISO 27001 Lead Auditor", "learner", true),
            enroll("ISO9001-B", "ISO 9001 Nội bộ", "instructor", true),
        ],
        Some(("ORG-1", "Công ty ABC")),
    );
    let cookie = login_ok(&e, id).await;
    let list = communities(&e, &cookie).await;
    assert_eq!(list.len(), 4, "{list:?}");
    assert_eq!(list[0]["kind"], "global", "global đứng đầu");
    let g = &list[0];
    assert_eq!(
        (g["role"].as_str(), g["access"].as_str()),
        (Some("member"), Some("full"))
    );
    let a = find(&list, "ISO 27001 Lead Auditor");
    assert_eq!(
        (a["kind"].as_str(), a["role"].as_str(), a["access"].as_str()),
        (Some("course"), Some("member"), Some("full"))
    );
    let b = find(&list, "ISO 9001 Nội bộ");
    assert_eq!(
        b["role"], "moderator",
        "giảng viên của khóa ⇒ moderator trong community khóa đó"
    );
    let o = find(&list, "Công ty ABC");
    assert_eq!(
        (o["kind"].as_str(), o["role"].as_str()),
        (Some("organization"), Some("member"))
    );
    // Đăng nhập lại không nhân bản community/membership.
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM communities")
        .fetch_one(&e.seeder)
        .await
        .unwrap();
    assert_eq!(n, 4);
}

#[tokio::test]
async fn non_member_cannot_see_or_get_community() {
    let Some(e) = setup().await else { return };
    let cookie_a = login_ok(
        &e,
        learner("A", vec![enroll("C1", "Khóa 1", "learner", true)], None),
    )
    .await;
    let cookie_b = login_ok(
        &e,
        learner("B", vec![enroll("C2", "Khóa 2", "learner", true)], None),
    )
    .await;
    let list_a = communities(&e, &cookie_a).await;
    let c1 = find(&list_a, "Khóa 1")["id"].as_str().unwrap().to_string();
    assert_eq!(
        send(
            &e.app,
            get(&format!("/api/communities/{c1}"), Some(&cookie_a))
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        send(
            &e.app,
            get(&format!("/api/communities/{c1}"), Some(&cookie_b))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(
            &e.app,
            get(
                &format!("/api/communities/{}", Uuid::now_v7()),
                Some(&cookie_b)
            )
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    let list_b = communities(&e, &cookie_b).await;
    assert!(list_b.iter().all(|c| c["name"] != "Khóa 1"));
    assert_eq!(
        send(&e.app, get("/api/communities", None)).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn losing_enrollment_downgrades_to_readonly_but_keeps_read() {
    let Some(e) = setup().await else { return };
    let mut id = learner(
        "Cô Lan",
        vec![
            enroll("C1", "Khóa 1", "instructor", true),
            enroll("C2", "Khóa 2", "learner", true),
        ],
        Some(("ORG-1", "Công ty ABC")),
    );
    let cookie = login_ok(&e, id.clone()).await;
    let list = communities(&e, &cookie).await;
    let c1 = find(&list, "Khóa 1")["id"].as_str().unwrap().to_string();
    let c2 = find(&list, "Khóa 2")["id"].as_str().unwrap().to_string();
    let q = send(&e.app, ask_req(&cookie, &c2)).await;
    assert_eq!(q.0, StatusCode::CREATED, "{}", q.2);
    let qid = serde_json::from_str::<serde_json::Value>(&q.2).unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();

    // LMS: khóa 2 hết hạn, khóa 1 bị gỡ khỏi danh sách, rời tổ chức.
    id.enrollments = vec![enroll("C2", "Khóa 2", "learner", false)];
    id.organization = None;
    e.lms.set_profile(id);
    age_sync(&e.seeder).await;
    let st = sync_stale(&e.db, e.lms.as_ref(), SyncPolicy::default())
        .await
        .unwrap();
    assert_eq!((st.leader, st.synced, st.failed), (true, 1, 0));

    let list = communities(&e, &cookie).await;
    assert_eq!(list.len(), 4, "không mất community nào: vẫn đọc được");
    for name in ["Khóa 1", "Khóa 2", "Công ty ABC"] {
        let c = find(&list, name);
        assert_eq!(
            (c["access"].as_str(), c["role"].as_str()),
            (Some("readonly"), Some("member")),
            "{name}"
        );
    }
    assert_eq!(
        find(&list, "Cộng đồng chung")["access"],
        "full",
        "community chung không bị ảnh hưởng"
    );
    // Vẫn đọc câu hỏi cũ, nhưng không ghi được (403) ở khóa đã hết hạn và ở khóa bị gỡ.
    assert_eq!(
        send(&e.app, get(&format!("/api/questions/{qid}"), Some(&cookie)))
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        send(&e.app, ask_req(&cookie, &c2)).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        send(&e.app, ask_req(&cookie, &c1)).await.0,
        StatusCode::FORBIDDEN
    );
}

#[tokio::test]
async fn manual_memberships_survive_sync_and_name_changes_propagate() {
    let Some(e) = setup().await else { return };
    let mut id = learner(
        "Chuyên gia",
        vec![enroll("C1", "Khóa 1", "learner", true)],
        None,
    );
    let cookie = login_ok(&e, id.clone()).await;
    let c1: Uuid = sqlx::query_scalar("SELECT id FROM communities WHERE lms_ref='C1'")
        .fetch_one(&e.seeder)
        .await
        .unwrap();
    // Admin community gán expert bằng tay (D2).
    sqlx::query("UPDATE memberships SET role='expert', source='manual' WHERE community_id=$1")
        .bind(c1)
        .execute(&e.seeder)
        .await
        .unwrap();
    id.enrollments = vec![enroll("C1", "Khóa 1 (đổi tên)", "learner", false)]; // hết hạn ghi danh
    e.lms.set_profile(id);
    age_sync(&e.seeder).await;
    sync_stale(&e.db, e.lms.as_ref(), SyncPolicy::default())
        .await
        .unwrap();
    let list = communities(&e, &cookie).await;
    let c = find(&list, "Khóa 1 (đổi tên)");
    assert_eq!(
        (c["role"].as_str(), c["access"].as_str()),
        (Some("expert"), Some("full")),
        "dòng manual không bị đồng bộ ghi đè"
    );
}

#[tokio::test]
async fn lms_disabled_revokes_sessions_and_deleted_account_is_locked() {
    let Some(e) = setup().await else { return };
    let mut id = learner("Bị khóa", vec![], None);
    let cookie = login_ok(&e, id.clone()).await;
    assert_eq!(
        send(&e.app, get("/api/me", Some(&cookie))).await.0,
        StatusCode::OK
    );
    id.is_active = false;
    e.lms.set_profile(id);
    age_sync(&e.seeder).await;
    sync_stale(&e.db, e.lms.as_ref(), SyncPolicy::default())
        .await
        .unwrap();
    assert_eq!(
        send(&e.app, get("/api/me", Some(&cookie))).await.0,
        StatusCode::UNAUTHORIZED
    );
    let st: String = sqlx::query_scalar("SELECT status FROM users WHERE display_name='Bị khóa'")
        .fetch_one(&e.seeder)
        .await
        .unwrap();
    assert_eq!(st, "lms_disabled");

    // Người dùng không còn tồn tại ở LMS (introspect NotFound) ⇒ deleted + thu hồi phiên.
    let ghost = learner("Ma", vec![], None);
    let gcookie = login_ok(&e, ghost.clone()).await;
    // Mock chỉ biết hồ sơ do issue_code đặt; xóa bằng cách chuyển lms_user_id ở DB sang id lạ.
    sqlx::query("UPDATE users SET lms_user_id = gen_random_uuid() WHERE display_name='Ma'")
        .execute(&e.seeder)
        .await
        .unwrap();
    age_sync(&e.seeder).await;
    let st = sync_stale(&e.db, e.lms.as_ref(), SyncPolicy::default())
        .await
        .unwrap();
    assert_eq!(st.deleted, 1, "{st:?}");
    assert_eq!(
        send(&e.app, get("/api/me", Some(&gcookie))).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn lms_failure_keeps_old_memberships() {
    let Some(e) = setup().await else { return };
    let id = learner(
        "Giữ nguyên",
        vec![enroll("C1", "Khóa 1", "learner", true)],
        None,
    );
    let cookie = login_ok(&e, id.clone()).await;
    *e.lms.clock_offset.lock().unwrap() = 10_000; // lệch đồng hồ ⇒ HMAC bị từ chối ⇒ lỗi S2S
    age_sync(&e.seeder).await;
    let st = sync_stale(&e.db, e.lms.as_ref(), SyncPolicy::default())
        .await
        .unwrap();
    assert_eq!((st.synced, st.failed), (0, 1));
    assert_eq!(
        communities(&e, &cookie).await.len(),
        2,
        "giữ nguyên khi LMS lỗi"
    );
    assert_eq!(
        send(&e.app, get("/api/me", Some(&cookie))).await.0,
        StatusCode::OK
    );
}

#[tokio::test]
async fn only_one_sync_runs_at_a_time() {
    let Some(e) = setup().await else { return };
    login_ok(&e, learner("X", vec![], None)).await;
    age_sync(&e.seeder).await;
    // Một phiên khác đang giữ khóa ⇒ sync_stale không làm gì.
    let mut holder = e.seeder.acquire().await.unwrap();
    let got: bool = sqlx::query_scalar("SELECT pg_try_advisory_lock($1)")
        .bind(SYNC_LOCK_KEY)
        .fetch_one(&mut *holder)
        .await
        .unwrap();
    assert!(got);
    let st = sync_stale(&e.db, e.lms.as_ref(), SyncPolicy::default())
        .await
        .unwrap();
    assert!(!st.leader && st.synced == 0, "{st:?}");
    sqlx::query("SELECT pg_advisory_unlock($1)")
        .bind(SYNC_LOCK_KEY)
        .execute(&mut *holder)
        .await
        .unwrap();
    drop(holder);
    let st = sync_stale(&e.db, e.lms.as_ref(), SyncPolicy::default())
        .await
        .unwrap();
    assert!(st.leader && st.synced == 1, "{st:?}");
}

#[tokio::test]
async fn suspended_user_sees_no_communities() {
    let Some(e) = setup().await else { return };
    let cookie = login_ok(
        &e,
        learner(
            "Bị đình chỉ",
            vec![enroll("C1", "Khóa 1", "learner", true)],
            None,
        ),
    )
    .await;
    let uid: Uuid = sqlx::query_scalar("SELECT id FROM users WHERE display_name='Bị đình chỉ'")
        .fetch_one(&e.seeder)
        .await
        .unwrap();
    sqlx::query("INSERT INTO user_sanctions(user_id,community_id,kind,reason,created_by) VALUES ($1,NULL,'suspend','t',$1)").bind(uid).execute(&e.seeder).await.unwrap();
    assert!(communities(&e, &cookie).await.is_empty());
}

/// `n` tài khoản quá hạn đồng bộ, LMS không biết ai trong số đó.
async fn stale_users(e: &Env, n: usize) -> Vec<Uuid> {
    let ids: Vec<Uuid> = (0..n).map(|_| Uuid::now_v7()).collect();
    sqlx::query("INSERT INTO users(id,lms_user_id,display_name,role_cache) SELECT u, u, 'Người thử', 'learner' FROM unnest($1::uuid[]) u")
        .bind(&ids)
        .execute(&e.seeder)
        .await
        .unwrap();
    age_sync(&e.seeder).await;
    ids
}

fn known(e: &Env, ids: &[Uuid], active: bool) {
    for id in ids {
        let mut p = learner("Người thử", vec![], None);
        p.lms_user_id = *id;
        p.is_active = active;
        e.lms.set_profile(p);
    }
}

async fn count(e: &Env, status: &str) -> i64 {
    sqlx::query_scalar("SELECT count(*) FROM users WHERE status = $1")
        .bind(status)
        .fetch_one(&e.seeder)
        .await
        .unwrap()
}

/// LMS chết giữa lượt: dừng sớm thay vì chờ hết giờ cho từng người, và không khóa ai kể cả người vừa bị báo "không tìm thấy".
#[tokio::test]
async fn sync_stops_early_when_lms_is_down() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    struct Dying(AtomicUsize);
    impl LmsClient for Dying {
        fn exchange<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> BoxFut<'a, Result<LmsIdentity, LmsError>> {
            Box::pin(async { Err(LmsError::Unavailable) })
        }
        fn introspect<'a>(&'a self, _: Uuid) -> BoxFut<'a, Result<LmsIdentity, LmsError>> {
            let n = self.0.fetch_add(1, Ordering::SeqCst);
            Box::pin(async move {
                Err(if n < 3 {
                    LmsError::NotFound
                } else {
                    LmsError::Unavailable
                })
            })
        }
    }
    let Some(e) = setup().await else { return };
    stale_users(&e, 60).await;
    let lms = Dying(AtomicUsize::new(0));
    let st = sync_stale(&e.db, &lms, SyncPolicy::default())
        .await
        .unwrap();
    assert_eq!((st.failed, st.held, st.deleted), (5, 3, 0), "{st:?}");
    assert_eq!(lms.0.load(Ordering::SeqCst), 8);
    assert_eq!(count(&e, "active").await, 60);
}

/// LMS trả sai hàng loạt: không ai bị khóa hay mất phiên, người khác vẫn được đồng bộ, và tự hồi phục khi LMS đúng lại.
#[tokio::test]
async fn mass_not_found_is_held_then_recovers() {
    let Some(e) = setup().await else { return };
    let id = learner("Đang học", vec![], None);
    let me = id.lms_user_id;
    let cookie = login_ok(&e, id).await;
    let ids = stale_users(&e, 39).await;
    known(&e, &ids[9..], true); // 9 người LMS "không tìm thấy", 30 người bình thường
    let mut off = learner("Đang học", vec![], None);
    off.lms_user_id = me;
    off.is_active = false; // người thứ mười: LMS báo tài khoản bị khóa
    e.lms.set_profile(off);

    let st = sync_stale(&e.db, e.lms.as_ref(), SyncPolicy::default())
        .await
        .unwrap();
    assert_eq!(
        (st.synced, st.held, st.deleted, st.disabled),
        (30, 10, 0, 0),
        "{st:?}"
    );
    assert_eq!(count(&e, "active").await, 40);
    assert_eq!(
        send(&e.app, get("/api/me", Some(&cookie))).await.0,
        StatusCode::OK,
        "phiên còn nguyên"
    );

    known(&e, &ids[..9], true);
    known(&e, &[me], true);
    let st = sync_stale(&e.db, e.lms.as_ref(), SyncPolicy::default())
        .await
        .unwrap();
    assert_eq!((st.synced, st.held), (10, 0), "tự hồi phục: {st:?}");
}

/// Người vận hành xác nhận số liệu đúng (nâng ngưỡng) thì khóa được; cả hai loại đều thu hồi phiên.
#[tokio::test]
async fn operator_can_allow_a_real_mass_removal() {
    let Some(e) = setup().await else { return };
    let id = learner("Hết hợp đồng", vec![], None);
    let me = id.lms_user_id;
    let cookie = login_ok(&e, id).await;
    let ids = stale_users(&e, 19).await;
    known(&e, &[me], false);
    known(&e, &ids[..9], false);
    let policy = SyncPolicy {
        max_lock_percent: 100,
        ..Default::default()
    };
    let st = sync_stale(&e.db, e.lms.as_ref(), policy).await.unwrap();
    assert_eq!((st.deleted, st.disabled, st.held), (10, 10, 0), "{st:?}");
    assert_eq!(
        (
            count(&e, "deleted").await,
            count(&e, "lms_disabled").await,
            count(&e, "active").await
        ),
        (10, 10, 0)
    );
    assert_eq!(
        send(&e.app, get("/api/me", Some(&cookie))).await.0,
        StatusCode::UNAUTHORIZED
    );
}

/// LMS sai một phần: mỗi lượt đều dưới 10% nhưng cộng dồn trong ngày thì không được vượt.
#[tokio::test]
async fn slow_leak_is_stopped_by_the_daily_total() {
    let Some(e) = setup().await else { return };
    let ids = stale_users(&e, 60).await;
    known(&e, &ids[6..], true);
    let st = sync_stale(&e.db, e.lms.as_ref(), SyncPolicy::default())
        .await
        .unwrap();
    assert_eq!((st.deleted, st.held), (6, 0), "đúng 10% vẫn khóa: {st:?}");

    known(&e, &ids[6..8], false);
    sqlx::query("UPDATE users SET last_sync_at = now() - interval '1 hour' WHERE status='active'")
        .execute(&e.seeder)
        .await
        .unwrap();
    let st = sync_stale(&e.db, e.lms.as_ref(), SyncPolicy::default())
        .await
        .unwrap();
    assert_eq!((st.synced, st.disabled, st.held), (52, 0, 2), "{st:?}");

    // Qua ngày: 2 người đó lại được xử lý bình thường.
    sqlx::query(
        "UPDATE users SET last_sync_at = now() - interval '25 hours' WHERE status='deleted'",
    )
    .execute(&e.seeder)
    .await
    .unwrap();
    let st = sync_stale(&e.db, e.lms.as_ref(), SyncPolicy::default())
        .await
        .unwrap();
    assert_eq!((st.disabled, st.held), (2, 0), "{st:?}");
}

/// Người bị giữ lại không được đứng mãi ở đầu hàng; một người lỗi dữ liệu không được dừng cả lượt.
#[tokio::test]
async fn held_or_broken_users_do_not_block_the_queue() {
    let Some(e) = setup().await else { return };
    let ids = stale_users(&e, 20).await;
    sqlx::query("UPDATE users SET last_sync_at = now() - interval '2 hours' WHERE id = ANY($1)")
        .bind(&ids[..10])
        .execute(&e.seeder)
        .await
        .unwrap();
    known(&e, &ids[10..], true);
    let mut broken = learner("", vec![], None); // tên rỗng: vi phạm ràng buộc của DB
    broken.lms_user_id = ids[10];
    e.lms.set_profile(broken);
    let policy = SyncPolicy {
        batch: 10,
        ..Default::default()
    };
    let st = sync_stale(&e.db, e.lms.as_ref(), policy).await.unwrap();
    assert_eq!((st.synced, st.held), (0, 10), "{st:?}");
    let st = sync_stale(&e.db, e.lms.as_ref(), policy).await.unwrap();
    assert_eq!((st.synced, st.failed, st.held), (9, 1, 0), "{st:?}");
}

/// Người dùng đăng nhập lại trong lúc lượt đồng bộ đang chạy: câu trả lời cũ của LMS không được khóa họ.
#[tokio::test]
async fn login_during_a_sync_run_wins() {
    struct LoginMeanwhile(PgPool);
    impl LmsClient for LoginMeanwhile {
        fn exchange<'a>(
            &'a self,
            _: &'a str,
            _: &'a str,
        ) -> BoxFut<'a, Result<LmsIdentity, LmsError>> {
            Box::pin(async { Err(LmsError::InvalidCode) })
        }
        fn introspect<'a>(&'a self, id: Uuid) -> BoxFut<'a, Result<LmsIdentity, LmsError>> {
            Box::pin(async move {
                sqlx::query("UPDATE users SET last_sync_at = now() WHERE lms_user_id = $1")
                    .bind(id)
                    .execute(&self.0)
                    .await
                    .unwrap();
                Err(LmsError::NotFound)
            })
        }
    }
    let Some(e) = setup().await else { return };
    stale_users(&e, 1).await;
    let st = sync_stale(
        &e.db,
        &LoginMeanwhile(e.seeder.clone()),
        SyncPolicy::default(),
    )
    .await
    .unwrap();
    assert_eq!((st.deleted, st.held), (0, 0), "{st:?}");
    assert_eq!(count(&e, "active").await, 1);
}

/// Hệ thống lớn: 8 người chỉ là 4% tổng số nhưng là 40% của lượt ⇒ vẫn phải dừng.
#[tokio::test]
async fn a_bad_batch_is_held_even_when_small_compared_to_all_accounts() {
    let Some(e) = setup().await else { return };
    stale_users(&e, 180).await;
    sqlx::query("UPDATE users SET last_sync_at = now()")
        .execute(&e.seeder)
        .await
        .unwrap();
    let ids: Vec<Uuid> = (0..20).map(|_| Uuid::now_v7()).collect();
    sqlx::query("INSERT INTO users(id,lms_user_id,display_name,role_cache,last_sync_at) SELECT u, u, 'Người thử', 'learner', now() - interval '1 hour' FROM unnest($1::uuid[]) u")
        .bind(&ids)
        .execute(&e.seeder)
        .await
        .unwrap();
    known(&e, &ids[8..], true);
    let st = sync_stale(&e.db, e.lms.as_ref(), SyncPolicy::default())
        .await
        .unwrap();
    assert_eq!((st.synced, st.held, st.deleted), (12, 8, 0), "{st:?}");
}
