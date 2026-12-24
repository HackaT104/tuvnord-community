#![allow(clippy::unwrap_used, clippy::expect_used)]
//! S7: báo cáo + snapshot, tự ẩn, hàng đợi, pre-moderation, hành động mod, silence/suspend, modlog (cùng transaction).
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

struct W {
    e: Env,
    x: Uuid,
    y: Uuid,
    a: Person,
    b: Person,
    c: Person,
    d: Person,
    m: Person,   // moderator
    adm: Person, // admin
    ro: Person,
    out: Person,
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
    let c = person(&e, "Lê Công", &[(x, "member", "full")]).await;
    let d = person(&e, "Phạm Dũng", &[(x, "member", "full")]).await;
    let m = person(&e, "Mod", &[(x, "moderator", "full")]).await;
    let adm = person(&e, "Admin", &[(x, "admin", "full")]).await;
    let ro = person(&e, "RO", &[(x, "member", "readonly")]).await;
    let out = person(&e, "Out", &[(y, "member", "full")]).await;
    Some(W {
        e,
        x,
        y,
        a,
        b,
        c,
        d,
        m,
        adm,
        ro,
        out,
    })
}

impl W {
    async fn sanction(
        &self,
        p: &Person,
        target: Uuid,
        kind: &str,
        hours: Option<i64>,
        reason: Option<&str>,
    ) -> (StatusCode, Value) {
        self.c(
            "POST",
            &format!("/api/communities/{}/sanctions", self.x),
            Some(p),
            Some(json!({"user_id": target, "kind": kind, "hours": hours, "reason": reason})),
        )
        .await
    }
    async fn post_answer(&self, q: &Uuid, p: &Person) -> (StatusCode, Value) {
        self.c(
            "POST",
            &format!("/api/questions/{q}/answers"),
            Some(p),
            Some(json!({"body_md": "Câu trả lời để thử hạn chế."})),
        )
        .await
    }
    async fn revoke(&self, p: &Person, id: i64, reason: Option<&str>) -> (StatusCode, Value) {
        self.c(
            "POST",
            &format!("/api/sanctions/{id}/revoke"),
            Some(p),
            Some(json!({"reason": reason})),
        )
        .await
    }
    async fn c(
        &self,
        m: &str,
        u: &str,
        p: Option<&Person>,
        b: Option<Value>,
    ) -> (StatusCode, Value) {
        call(&self.e.app, m, u, p, b).await
    }
    async fn ask(&self, p: &Person, title: &str) -> Uuid {
        let (st, q) = self
            .c(
                "POST",
                &format!("/api/communities/{}/questions", self.x),
                Some(p),
                Some(json!({"title": title, "body_md": "Nội dung gốc đủ dài."})),
            )
            .await;
        assert_eq!(st, StatusCode::CREATED, "{q}");
        uid(&q)
    }
    async fn answer(&self, p: &Person, q: Uuid, body: &str) -> Value {
        let (st, a) = self
            .c(
                "POST",
                &format!("/api/questions/{q}/answers"),
                Some(p),
                Some(json!({"body_md": body})),
            )
            .await;
        assert_eq!(st, StatusCode::CREATED, "{a}");
        a
    }
    async fn qstatus(&self, q: Uuid) -> String {
        sqlx::query_scalar("SELECT status FROM questions WHERE id=$1")
            .bind(q)
            .fetch_one(&self.e.seeder)
            .await
            .unwrap()
    }
    async fn acount(&self, q: Uuid) -> i32 {
        sqlx::query_scalar("SELECT answer_count FROM questions WHERE id=$1")
            .bind(q)
            .fetch_one(&self.e.seeder)
            .await
            .unwrap()
    }
    async fn flag(&self, p: &Person, kind: &str, id: Uuid, reason: &str) -> StatusCode {
        self.c(
            "POST",
            &format!("/api/flags/{kind}/{id}"),
            Some(p),
            Some(json!({"reason": reason})),
        )
        .await
        .0
    }
    async fn modact(
        &self,
        p: &Person,
        kind: &str,
        id: Uuid,
        action: &str,
        reason: Option<&str>,
    ) -> StatusCode {
        self.c(
            "POST",
            &format!("/api/moderation/{kind}/{id}"),
            Some(p),
            Some(json!({"action": action, "reason": reason})),
        )
        .await
        .0
    }
    async fn logs(&self) -> Vec<(String, Option<Uuid>, bool)> {
        sqlx::query_as(
            "SELECT kind, actor_id, is_revert FROM modlog WHERE community_id=$1 ORDER BY id",
        )
        .bind(self.x)
        .fetch_all(&self.e.seeder)
        .await
        .unwrap()
    }
    async fn queue(&self, p: &Person) -> (StatusCode, Value) {
        self.c(
            "GET",
            &format!("/api/communities/{}/review-queue", self.x),
            Some(p),
            None,
        )
        .await
    }
    async fn types(&self, p: &Person) -> Vec<String> {
        let (_, v) = self.c("GET", "/api/notifications", Some(p), None).await;
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["type"].as_str().unwrap().to_string())
            .collect()
    }
    async fn premod(&self, on: bool, newcomer: i32) {
        sqlx::query(
            "UPDATE communities SET pre_moderation=$2, newcomer_premod_posts=$3 WHERE id=$1",
        )
        .bind(self.x)
        .bind(on)
        .bind(newcomer)
        .execute(&self.e.seeder)
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn flag_snapshot_autohide_and_queue() {
    let Some(w) = world().await else { return };
    let q = w.ask(&w.a, "Câu hỏi sẽ bị báo cáo nhiều lần").await;
    let ans = uid(&w.answer(&w.b, q, "Một câu trả lời sẽ bị báo cáo.").await);
    assert_eq!(w.acount(q).await, 1);
    // Quyền báo cáo.
    assert_eq!(
        w.flag(&w.a, "question", q, "Tự báo cáo").await,
        StatusCode::FORBIDDEN,
        "không tự báo cáo"
    );
    assert_eq!(
        w.flag(&w.ro, "question", q, "Chỉ đọc").await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        w.flag(&w.out, "question", q, "Người ngoài").await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.flag(&w.b, "question", q, "ab").await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "lý do quá ngắn"
    );
    assert_eq!(
        w.flag(&w.b, "planet", q, "Lý do hợp lệ").await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        w.flag(&w.b, "question", Uuid::now_v7(), "Lý do hợp lệ")
            .await,
        StatusCode::NOT_FOUND
    );
    // Hai báo cáo + một lặp lại (idempotent) ⇒ chưa đủ ngưỡng.
    assert_eq!(
        w.flag(&w.b, "question", q, "Quảng cáo trá hình").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        w.flag(&w.b, "question", q, "Quảng cáo trá hình").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        w.flag(&w.c, "question", q, "Nội dung spam").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.qstatus(q).await, "open");
    // Tác giả sửa bài SAU báo cáo: snapshot không đổi.
    let (st, _) = w
        .c(
            "PATCH",
            &format!("/api/questions/{q}"),
            Some(&w.a),
            Some(json!({"body_md": "Đã SỬA hoàn toàn nội dung này."})),
        )
        .await;
    assert!(st.is_success());
    let (st, qu) = w.queue(&w.m).await;
    assert_eq!(st, StatusCode::OK, "{qu}");
    let it = &qu["items"][0];
    assert_eq!(
        (it["kind"].as_str(), it["flag_count"].as_i64()),
        (Some("flag"), Some(2))
    );
    assert!(
        it["snapshot"]
            .as_str()
            .unwrap()
            .contains("Nội dung gốc đủ dài"),
        "snapshot = nội dung lúc báo cáo"
    );
    assert!(it["current_excerpt"].as_str().unwrap().contains("Đã SỬA"));
    assert_eq!(it["reasons"].as_array().unwrap().len(), 2);
    assert!(
        !qu.to_string().contains(&w.b.id.to_string()),
        "không lộ danh tính người báo cáo"
    );
    // Hàng đợi chỉ cho staff.
    assert_eq!(w.queue(&w.a).await.0, StatusCode::FORBIDDEN);
    assert_eq!(w.queue(&w.out).await.0, StatusCode::NOT_FOUND);
    assert_eq!(w.queue(&w.ro).await.0, StatusCode::FORBIDDEN);
    // Báo cáo thứ 3 ⇒ tự ẩn, modlog 'hide' do hệ thống (actor NULL), vẫn chờ mod xác nhận.
    assert_eq!(
        w.flag(&w.d, "question", q, "Không phù hợp").await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.qstatus(q).await, "hidden");
    assert_eq!(w.logs().await, vec![("hide".to_string(), None, false)]);
    assert_eq!(
        w.c("GET", &format!("/api/questions/{q}"), Some(&w.b), None)
            .await
            .0,
        StatusCode::NOT_FOUND,
        "ẩn với người khác"
    );
    assert_eq!(
        w.c("GET", &format!("/api/questions/{q}"), Some(&w.a), None)
            .await
            .0,
        StatusCode::OK,
        "tác giả vẫn thấy"
    );
    assert_eq!(
        w.c("GET", &format!("/api/questions/{q}"), Some(&w.m), None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        w.flag(&w.b, "question", q, "Báo cáo thêm").await,
        StatusCode::NOT_FOUND,
        "đã ẩn ⇒ người khác không thấy để báo cáo"
    );
    let (_, qu) = w.queue(&w.m).await;
    assert_eq!(qu["items"][0]["flag_count"], 3);
    // Bỏ qua báo cáo ⇒ khôi phục + modlog dismiss + restore; mục đóng; xử lý lần hai ⇒ 409.
    let item = qu["items"][0]["id"].as_i64().unwrap();
    assert_eq!(
        w.c(
            "POST",
            &format!("/api/review-items/{item}/resolve"),
            Some(&w.a),
            Some(json!({"action": "dismiss"}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.c(
            "POST",
            &format!("/api/review-items/{item}/resolve"),
            Some(&w.out),
            Some(json!({"action": "dismiss"}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.c(
            "POST",
            &format!("/api/review-items/{item}/resolve"),
            Some(&w.m),
            Some(json!({"action": "approve"}))
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "approve không dành cho flag"
    );
    assert_eq!(
        w.c(
            "POST",
            &format!("/api/review-items/{item}/resolve"),
            Some(&w.m),
            Some(json!({"action": "dismiss", "reason": "Không vi phạm"}))
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.qstatus(q).await, "open");
    let kinds: Vec<String> = w.logs().await.into_iter().map(|l| l.0).collect();
    assert_eq!(kinds, vec!["hide", "dismiss", "restore"]);
    assert_eq!(
        w.c(
            "POST",
            &format!("/api/review-items/{item}/resolve"),
            Some(&w.m),
            Some(json!({"action": "dismiss"}))
        )
        .await
        .0,
        StatusCode::CONFLICT
    );
    assert_eq!(w.queue(&w.m).await.1["items"].as_array().unwrap().len(), 0);

    // Báo cáo mới sau khi đã đóng ⇒ tạo mục mới; gỡ bài ⇒ 'remove'.
    assert_eq!(
        w.flag(&w.c, "answer", ans, "Trả lời sai").await,
        StatusCode::NO_CONTENT
    );
    let (_, qu) = w.queue(&w.m).await;
    let item2 = qu["items"][0]["id"].as_i64().unwrap();
    assert_eq!(
        w.c(
            "POST",
            &format!("/api/review-items/{item2}/resolve"),
            Some(&w.m),
            Some(json!({"action": "remove"}))
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "remove cần lý do"
    );
    assert_eq!(
        w.c(
            "POST",
            &format!("/api/review-items/{item2}/resolve"),
            Some(&w.m),
            Some(json!({"action": "remove", "reason": "Sai kiến thức"}))
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let st: String = sqlx::query_scalar("SELECT status FROM answers WHERE id=$1")
        .bind(ans)
        .fetch_one(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(st, "deleted");
    assert_eq!(w.acount(q).await, 0, "bộ đếm giảm khi câu trả lời bị gỡ");
    // Tác giả câu trả lời nhận thông báo (không lộ mod).
    drain(&w.e).await;
    assert_eq!(w.types(&w.b).await, vec!["moderated_remove"]);
    assert!(
        w.c("GET", "/api/notifications", Some(&w.b), None).await.1["items"][0]["actor_name"]
            .is_null()
    );
}

#[tokio::test]
async fn concurrent_flags_hide_exactly_once() {
    let Some(w) = world().await else { return };
    let q = w
        .ask(&w.a, "Câu hỏi bị nhiều người báo cáo đồng thời")
        .await;
    let others: Vec<Person> = {
        let mut v = vec![];
        for i in 0..6 {
            v.push(person(&w.e, &format!("Người {i}"), &[(w.x, "member", "full")]).await);
        }
        v
    };
    let (r0, r1, r2, r3, r4, r5) = tokio::join!(
        w.flag(&others[0], "question", q, "Báo cáo đồng thời"),
        w.flag(&others[1], "question", q, "Báo cáo đồng thời"),
        w.flag(&others[2], "question", q, "Báo cáo đồng thời"),
        w.flag(&others[3], "question", q, "Báo cáo đồng thời"),
        w.flag(&others[4], "question", q, "Báo cáo đồng thời"),
        w.flag(&others[5], "question", q, "Báo cáo đồng thời")
    );
    let rs = [r0, r1, r2, r3, r4, r5];
    assert!(
        rs.iter()
            .all(|s| *s == StatusCode::NO_CONTENT || *s == StatusCode::NOT_FOUND),
        "{rs:?}"
    );
    assert_eq!(w.qstatus(q).await, "hidden");
    let hides = w.logs().await.into_iter().filter(|l| l.0 == "hide").count();
    assert_eq!(hides, 1, "tự ẩn đúng một lần");
}

#[tokio::test]
async fn direct_moderation_all_kinds_and_status_restore() {
    let Some(w) = world().await else { return };
    let q = w.ask(&w.a, "Câu hỏi để thử hành động trực tiếp").await;
    let ans = uid(&w
        .answer(&w.b, q, "Câu trả lời để thử ẩn và khôi phục.")
        .await);
    let (_, cm) = w
        .c(
            "POST",
            &format!("/api/questions/{q}/comments"),
            Some(&w.c),
            Some(json!({"body": "Bình luận để thử."})),
        )
        .await;
    let cid = uid(&cm);
    let (_, cat) = w
        .c(
            "POST",
            &format!("/api/communities/{}/categories", w.x),
            Some(&w.adm),
            Some(json!({"slug": "chung", "name": "Chung"})),
        )
        .await;
    // Việc tạo chuyên mục cũng vào nhật ký; bỏ đi để đếm riêng hành động kiểm duyệt.
    sqlx::query("DELETE FROM modlog")
        .execute(&w.e.seeder)
        .await
        .unwrap();
    let (_, tp) = w
        .c(
            "POST",
            &format!("/api/categories/{}/topics", uid(&cat)),
            Some(&w.a),
            Some(json!({"title": "Chủ đề để thử mod", "body_md": "Bài đầu tiên."})),
        )
        .await;
    let t = uid(&tp);
    let (_, ps) = w
        .c(
            "POST",
            &format!("/api/topics/{t}/posts"),
            Some(&w.b),
            Some(json!({"body_md": "Bài trả lời trong chủ đề."})),
        )
        .await;
    let p2 = uid(&ps);

    // Quyền: thành viên thường 403, người ngoài 404, thiếu lý do 422, action lạ 422.
    assert_eq!(
        w.modact(&w.a, "question", q, "hide", Some("Không có quyền"))
            .await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        w.modact(&w.out, "question", q, "hide", Some("Người ngoài"))
            .await,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.modact(&w.m, "question", q, "hide", None).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        w.modact(&w.m, "question", q, "hide", Some("ab")).await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        w.modact(&w.m, "question", q, "nuke", Some("Hành động lạ"))
            .await,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(w.qstatus(q).await, "open");
    assert!(w.logs().await.is_empty(), "thất bại ⇒ không modlog");

    // Câu hỏi ĐÓNG: ẩn rồi khôi phục ⇒ vẫn đóng.
    sqlx::query("UPDATE questions SET status='closed', close_reason='duplicate' WHERE id=$1")
        .bind(q)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(
        w.modact(&w.m, "question", q, "hide", Some("Ẩn để kiểm tra"))
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.qstatus(q).await, "hidden");
    assert_eq!(
        w.modact(&w.m, "question", q, "hide", Some("Ẩn lần hai"))
            .await,
        StatusCode::CONFLICT,
        "đã ẩn"
    );
    assert_eq!(
        w.modact(&w.m, "question", q, "restore", Some("Khôi phục"))
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        w.qstatus(q).await,
        "closed",
        "khôi phục đúng trạng thái trước đó"
    );
    assert_eq!(
        w.modact(&w.m, "question", q, "restore", Some("Khôi phục"))
            .await,
        StatusCode::CONFLICT,
        "đang công khai"
    );
    sqlx::query("UPDATE questions SET status='open', close_reason=NULL WHERE id=$1")
        .bind(q)
        .execute(&w.e.seeder)
        .await
        .unwrap();

    // Câu trả lời: ẩn ⇒ đếm giảm & bỏ accepted; khôi phục ⇒ đếm tăng.
    assert!(
        w.c(
            "PUT",
            &format!("/api/questions/{q}/accepted-answer"),
            Some(&w.a),
            Some(json!({"answer_id": ans}))
        )
        .await
        .0
        .is_success()
    );
    assert_eq!(
        w.modact(&w.m, "answer", ans, "hide", Some("Ẩn thử")).await,
        StatusCode::NO_CONTENT
    );
    let acc: Option<Uuid> =
        sqlx::query_scalar("SELECT accepted_answer_id FROM questions WHERE id=$1")
            .bind(q)
            .fetch_one(&w.e.seeder)
            .await
            .unwrap();
    assert_eq!((w.acount(q).await, acc), (0, None));
    assert_eq!(
        w.modact(&w.m, "answer", ans, "restore", Some("Khôi phục"))
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.acount(q).await, 1);

    // Bình luận, topic (trạng thái 'hidden' mới), post.
    assert_eq!(
        w.modact(&w.m, "comment", cid, "remove", Some("Gỡ bình luận"))
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        w.modact(&w.m, "topic", t, "hide", Some("Ẩn chủ đề")).await,
        StatusCode::NO_CONTENT
    );
    let ts: String = sqlx::query_scalar("SELECT status FROM topics WHERE id=$1")
        .bind(t)
        .fetch_one(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(ts, "hidden");
    assert_eq!(
        w.c("GET", &format!("/api/topics/{t}"), Some(&w.c), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.modact(&w.m, "topic", t, "restore", Some("Khôi phục chủ đề"))
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        w.c("GET", &format!("/api/topics/{t}"), Some(&w.c), None)
            .await
            .0,
        StatusCode::OK
    );
    assert_eq!(
        w.modact(&w.m, "post", p2, "remove", Some("Gỡ bài")).await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        w.modact(&w.m, "post", p2, "restore", Some("Khôi phục bài"))
            .await,
        StatusCode::NO_CONTENT
    );
    // Mọi hành động thành công ⇒ đúng một dòng modlog, có actor, restore là revert.
    let logs = w.logs().await;
    assert_eq!(logs.len(), 9, "{logs:?}");
    assert!(logs.iter().all(|l| l.1 == Some(w.m.id)));
    assert_eq!(logs.iter().filter(|l| l.2).count(), 4, "4 lần restore");
    // Moderator chỉ-đọc không làm được (cả policy lẫn RLS).
    let mro = person(&w.e, "Mod RO", &[(w.x, "moderator", "readonly")]).await;
    assert_eq!(
        w.modact(&mro, "question", q, "hide", Some("Chỉ đọc")).await,
        StatusCode::FORBIDDEN
    );
    assert_eq!(w.qstatus(q).await, "open");
    // modlog đọc được bởi staff, không bởi member.
    let (st, lg) = w
        .c(
            "GET",
            &format!("/api/communities/{}/modlog", w.x),
            Some(&w.m),
            None,
        )
        .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(lg["items"].as_array().unwrap().len(), 9);
    assert_eq!(
        w.c(
            "GET",
            &format!("/api/communities/{}/modlog", w.x),
            Some(&w.a),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        w.c(
            "GET",
            &format!("/api/communities/{}/modlog", w.x),
            Some(&w.out),
            None
        )
        .await
        .0,
        StatusCode::NOT_FOUND
    );
}

#[tokio::test]
async fn pre_moderation_pending_is_invisible_until_approved() {
    let Some(w) = world().await else { return };
    w.premod(true, 0).await;
    // Người theo dõi community để kiểm tra thông báo chỉ phát khi được duyệt.
    assert_eq!(
        w.c(
            "PUT",
            &format!("/api/watches/community/{}", w.x),
            Some(&w.c),
            Some(json!({"level": "watching"}))
        )
        .await
        .0,
        StatusCode::OK
    );
    let (st, q) = w.c("POST", &format!("/api/communities/{}/questions", w.x), Some(&w.a), Some(json!({"title": "Câu hỏi chờ kiểm duyệt trước", "body_md": "Nội dung từ khóa duyetnhe."}))).await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(q["status"], "pending");
    let qid = uid(&q);
    drain(&w.e).await;
    // Không ai khác thấy: GET, danh sách, tìm kiếm, thông báo.
    assert_eq!(
        w.c("GET", &format!("/api/questions/{qid}"), Some(&w.b), None)
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.c("GET", &format!("/api/questions/{qid}"), Some(&w.a), None)
            .await
            .0,
        StatusCode::OK,
        "tác giả thấy"
    );
    assert_eq!(
        w.c("GET", &format!("/api/questions/{qid}"), Some(&w.m), None)
            .await
            .0,
        StatusCode::OK,
        "mod thấy"
    );
    let (_, list) = w
        .c(
            "GET",
            &format!("/api/communities/{}/questions", w.x),
            Some(&w.b),
            None,
        )
        .await;
    assert_eq!(list["items"].as_array().unwrap().len(), 0);
    let (_, sr) = w
        .c(
            "GET",
            &format!("/api/search?q=duyetnhe&community_id={}", w.x),
            Some(&w.b),
            None,
        )
        .await;
    assert_eq!(sr["items"].as_array().unwrap().len(), 0);
    assert!(
        w.types(&w.c).await.is_empty(),
        "chưa duyệt ⇒ không thông báo theo dõi"
    );
    // Người khác không trả lời được câu hỏi chờ duyệt.
    assert!(matches!(
        w.c(
            "POST",
            &format!("/api/questions/{qid}/answers"),
            Some(&w.b),
            Some(json!({"body_md": "Thử trả lời câu chờ duyệt."}))
        )
        .await
        .0,
        StatusCode::NOT_FOUND | StatusCode::FORBIDDEN
    ));
    // Hàng đợi.
    let (_, qu) = w.queue(&w.m).await;
    assert_eq!(qu["items"].as_array().unwrap().len(), 1);
    assert_eq!(qu["items"][0]["kind"], "pre_moderation");
    let item = qu["items"][0]["id"].as_i64().unwrap();
    assert_eq!(
        w.c(
            "POST",
            &format!("/api/review-items/{item}/resolve"),
            Some(&w.m),
            Some(json!({"action": "dismiss"}))
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        w.c(
            "POST",
            &format!("/api/review-items/{item}/resolve"),
            Some(&w.m),
            Some(json!({"action": "approve"}))
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.qstatus(qid).await, "open");
    drain(&w.e).await;
    assert_eq!(
        w.types(&w.c).await,
        vec!["new_question"],
        "được duyệt ⇒ lúc này mới thông báo"
    );
    assert_eq!(w.types(&w.a).await, vec!["moderated_approve"]);
    let (_, list) = w
        .c(
            "GET",
            &format!("/api/communities/{}/questions", w.x),
            Some(&w.b),
            None,
        )
        .await;
    assert_eq!(list["items"].as_array().unwrap().len(), 1);
    // Mod/expert được miễn.
    let (_, qm) = w
        .c(
            "POST",
            &format!("/api/communities/{}/questions", w.x),
            Some(&w.m),
            Some(json!({"title": "Câu hỏi của điều hành viên", "body_md": "Được miễn duyệt."})),
        )
        .await;
    assert_eq!(qm["status"], "open");

    // Câu trả lời chờ duyệt: không tính vào answer_count; duyệt ⇒ tính. Từ chối ⇒ gỡ + thông báo.
    let (_, a1) = w
        .c(
            "POST",
            &format!("/api/questions/{qid}/answers"),
            Some(&w.b),
            Some(json!({"body_md": "Câu trả lời chờ duyệt số một."})),
        )
        .await;
    assert_eq!(a1["status"], "pending");
    assert_eq!(w.acount(qid).await, 0);
    let (_, a2) = w
        .c(
            "POST",
            &format!("/api/questions/{qid}/answers"),
            Some(&w.d),
            Some(json!({"body_md": "Câu trả lời chờ duyệt số hai."})),
        )
        .await;
    let (_, qu) = w.queue(&w.m).await;
    let items = qu["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    let id_of = |t: Uuid| {
        items
            .iter()
            .find(|i| i["target_id"] == t.to_string())
            .unwrap()["id"]
            .as_i64()
            .unwrap()
    };
    assert_eq!(
        w.c(
            "POST",
            &format!("/api/review-items/{}/resolve", id_of(uid(&a1))),
            Some(&w.m),
            Some(json!({"action": "approve"}))
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.acount(qid).await, 1);
    assert_eq!(
        w.c(
            "POST",
            &format!("/api/review-items/{}/resolve", id_of(uid(&a2))),
            Some(&w.m),
            Some(json!({"action": "reject"}))
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "reject cần lý do"
    );
    assert_eq!(
        w.c(
            "POST",
            &format!("/api/review-items/{}/resolve", id_of(uid(&a2))),
            Some(&w.m),
            Some(json!({"action": "reject", "reason": "Không liên quan"}))
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.acount(qid).await, 1);
    drain(&w.e).await;
    assert_eq!(w.types(&w.d).await, vec!["moderated_reject"]);
    assert_eq!(
        w.types(&w.a)
            .await
            .iter()
            .filter(|t| *t == "answer")
            .count(),
        1,
        "a nhận thông báo câu trả lời đã duyệt, không nhận cái bị từ chối"
    );

    // Topic: pending cùng bài đầu; duyệt ⇒ cả hai công khai. Post trong topic có category pre-moderation.
    w.premod(false, 0).await;
    let (_, cat) = w
        .c(
            "POST",
            &format!("/api/communities/{}/categories", w.x),
            Some(&w.adm),
            Some(json!({"slug": "duyet", "name": "Duyệt trước"})),
        )
        .await;
    sqlx::query("UPDATE categories SET pre_moderation = true WHERE id=$1")
        .bind(uid(&cat))
        .execute(&w.e.seeder)
        .await
        .unwrap();
    let (st, tp) = w.c("POST", &format!("/api/categories/{}/topics", uid(&cat)), Some(&w.a), Some(json!({"title": "Chủ đề trong chuyên mục duyệt trước", "body_md": "Bài đầu cần duyệt."}))).await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(tp["status"], "pending");
    let t = uid(&tp);
    assert_eq!(
        w.c(
            "GET",
            &format!("/api/communities/{}/topics", w.x),
            Some(&w.b),
            None
        )
        .await
        .1["items"]
            .as_array()
            .unwrap()
            .len(),
        0
    );
    let (_, qu) = w.queue(&w.m).await;
    let item = qu["items"][0]["id"].as_i64().unwrap();
    assert_eq!(
        w.c(
            "POST",
            &format!("/api/review-items/{item}/resolve"),
            Some(&w.m),
            Some(json!({"action": "approve"}))
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let post1: String =
        sqlx::query_scalar("SELECT status FROM posts WHERE topic_id=$1 AND post_number=1")
            .bind(t)
            .fetch_one(&w.e.seeder)
            .await
            .unwrap();
    assert_eq!(post1, "visible");
    assert_eq!(
        w.c(
            "GET",
            &format!("/api/communities/{}/topics", w.x),
            Some(&w.b),
            None
        )
        .await
        .1["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    // Post chờ duyệt giữ số thứ tự; người khác không thấy; duyệt ⇒ thấy.
    let (st, pp) = w
        .c(
            "POST",
            &format!("/api/topics/{t}/posts"),
            Some(&w.b),
            Some(json!({"body_md": "Bài trả lời cần duyệt trước."})),
        )
        .await;
    assert_eq!(st, StatusCode::CREATED);
    assert_eq!(
        (pp["status"].as_str(), pp["post_number"].as_i64()),
        (Some("pending"), Some(2))
    );
    let (_, pg) = w
        .c("GET", &format!("/api/topics/{t}/posts"), Some(&w.c), None)
        .await;
    assert_eq!(pg["items"].as_array().unwrap().len(), 1);
    let (_, pg) = w
        .c("GET", &format!("/api/topics/{t}/posts"), Some(&w.b), None)
        .await;
    assert_eq!(
        pg["items"].as_array().unwrap().len(),
        2,
        "tác giả thấy bài của mình"
    );
    let (_, qu) = w.queue(&w.m).await;
    let item = qu["items"][0]["id"].as_i64().unwrap();
    assert_eq!(
        w.c(
            "POST",
            &format!("/api/review-items/{item}/resolve"),
            Some(&w.m),
            Some(json!({"action": "approve"}))
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let (_, pg) = w
        .c("GET", &format!("/api/topics/{t}/posts"), Some(&w.c), None)
        .await;
    assert_eq!(pg["items"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn newcomer_rule_applies_until_enough_approved() {
    let Some(w) = world().await else { return };
    w.premod(false, 2).await; // người mới: 2 nội dung đầu phải duyệt
    let mut ids = vec![];
    for i in 0..3 {
        let (st, q) = w.c("POST", &format!("/api/communities/{}/questions", w.x), Some(&w.a), Some(json!({"title": format!("Câu hỏi người mới số {i} đủ dài"), "body_md": "Nội dung đủ dài."}))).await;
        assert_eq!(st, StatusCode::CREATED);
        ids.push((uid(&q), q["status"].as_str().unwrap().to_string()));
    }
    // Chưa có gì công khai ⇒ cả 3 đều pending (đếm nội dung CÔNG KHAI, không đếm số đã gửi).
    assert!(ids.iter().all(|i| i.1 == "pending"), "{ids:?}");
    let (_, qu) = w.queue(&w.m).await;
    for it in qu["items"].as_array().unwrap().iter().take(2) {
        let id = it["id"].as_i64().unwrap();
        assert_eq!(
            w.c(
                "POST",
                &format!("/api/review-items/{id}/resolve"),
                Some(&w.m),
                Some(json!({"action": "approve"}))
            )
            .await
            .0,
            StatusCode::NO_CONTENT
        );
    }
    let (_, q4) = w.c("POST", &format!("/api/communities/{}/questions", w.x), Some(&w.a), Some(json!({"title": "Câu hỏi sau khi đã được duyệt hai bài", "body_md": "Nội dung đủ dài."}))).await;
    assert_eq!(
        q4["status"], "open",
        "đủ 2 nội dung công khai ⇒ không còn chờ duyệt"
    );
    // Cài đặt: chỉ Admin; ghi modlog.
    assert_eq!(
        w.c(
            "PUT",
            &format!("/api/communities/{}/moderation-settings", w.x),
            Some(&w.m),
            Some(json!({"pre_moderation": true, "newcomer_premod_posts": 5}))
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        w.c(
            "PUT",
            &format!("/api/communities/{}/moderation-settings", w.x),
            Some(&w.adm),
            Some(json!({"pre_moderation": true, "newcomer_premod_posts": 99}))
        )
        .await
        .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (st, v) = w
        .c(
            "PUT",
            &format!("/api/communities/{}/moderation-settings", w.x),
            Some(&w.adm),
            Some(json!({"pre_moderation": true, "newcomer_premod_posts": 5})),
        )
        .await;
    assert_eq!(
        (st, v["pre_moderation"].as_bool()),
        (StatusCode::OK, Some(true))
    );
    assert_eq!(
        w.c(
            "GET",
            &format!("/api/communities/{}/moderation-settings", w.x),
            Some(&w.m),
            None
        )
        .await
        .1["newcomer_premod_posts"],
        5
    );
    assert!(w.logs().await.iter().any(|l| l.0 == "setting_change"));
}

#[tokio::test]
async fn sanctions_silence_suspend_revoke_and_expiry() {
    let Some(w) = world().await else { return };
    let q = w.ask(&w.b, "Câu hỏi để thử hạn chế người dùng").await;
    // Quyền & ràng buộc.
    assert_eq!(
        w.sanction(&w.a, w.c.id, "silence", Some(1), Some("Không đủ quyền"))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        w.sanction(&w.out, w.c.id, "silence", Some(1), Some("Người ngoài"))
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.sanction(&w.m, w.c.id, "silence", Some(1), None).await.0,
        StatusCode::UNPROCESSABLE_ENTITY,
        "cần lý do"
    );
    assert_eq!(
        w.sanction(&w.m, w.c.id, "ban", Some(1), Some("Loại lạ"))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        w.sanction(&w.m, w.c.id, "silence", Some(0), Some("Thời hạn sai"))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        w.sanction(&w.m, w.m.id, "silence", Some(1), Some("Tự xử lý"))
            .await
            .0,
        StatusCode::FORBIDDEN,
        "không tự xử lý"
    );
    assert_eq!(
        w.sanction(&w.m, w.adm.id, "silence", Some(1), Some("Xử lý admin"))
            .await
            .0,
        StatusCode::FORBIDDEN,
        "không xử lý cấp cao hơn"
    );
    assert_eq!(
        w.sanction(&w.m, w.out.id, "silence", Some(1), Some("Ngoài community"))
            .await
            .0,
        StatusCode::NOT_FOUND,
        "không dò được người ngoài"
    );
    let m2 = person(&w.e, "Mod Hai", &[(w.x, "moderator", "full")]).await;
    assert_eq!(
        w.sanction(&w.m, m2.id, "silence", Some(1), Some("Ngang cấp"))
            .await
            .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        w.sanction(&w.adm, m2.id, "silence", Some(1), Some("Admin xử lý mod"))
            .await
            .0,
        StatusCode::CREATED
    );
    assert!(w.logs().await.len() == 1);

    // Silence: không đăng được nhưng vẫn đọc được.
    let (st, sv) = w
        .sanction(&w.m, w.c.id, "silence", Some(24), Some("Spam bình luận"))
        .await;
    assert_eq!(st, StatusCode::CREATED, "{sv}");
    assert_eq!(sv["active"], true);
    let sid = sv["id"].as_i64().unwrap();
    assert_eq!(w.post_answer(&q, &w.c).await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        w.c("GET", &format!("/api/questions/{q}"), Some(&w.c), None)
            .await
            .0,
        StatusCode::OK
    );
    // Hết hạn được kiểm LÚC ĐỌC (không chờ job dọn).
    sqlx::query("UPDATE user_sanctions SET expires_at = now() - interval '1 second' WHERE id=$1")
        .bind(sid)
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(
        w.post_answer(&q, &w.c).await.0,
        StatusCode::CREATED,
        "đã hết hạn"
    );
    let (_, list) = w
        .c(
            "GET",
            &format!("/api/communities/{}/sanctions", w.x),
            Some(&w.m),
            None,
        )
        .await;
    assert_eq!(
        list.as_array()
            .unwrap()
            .iter()
            .find(|s| s["id"] == sid)
            .unwrap()["active"],
        false
    );
    assert_eq!(
        w.c(
            "GET",
            &format!("/api/communities/{}/sanctions", w.x),
            Some(&w.a),
            None
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    // Suspend: mất mọi quyền ⇒ thu hồi ⇒ trở lại; thu hồi hai lần ⇒ 409; member không thu hồi được.
    let (_, sv) = w
        .sanction(&w.m, w.d.id, "suspend", None, Some("Vi phạm nghiêm trọng"))
        .await;
    let sid = sv["id"].as_i64().unwrap();
    assert!(matches!(
        w.c("GET", &format!("/api/questions/{q}"), Some(&w.d), None)
            .await
            .0,
        StatusCode::NOT_FOUND | StatusCode::FORBIDDEN | StatusCode::UNAUTHORIZED
    ));
    assert!(!w.post_answer(&q, &w.d).await.0.is_success());
    assert_eq!(
        w.revoke(&w.a, sid, Some("Không đủ quyền")).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.revoke(&w.out, sid, Some("Người ngoài")).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        w.revoke(&w.m, sid, None).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    assert_eq!(
        w.revoke(&w.m, sid, Some("Đã xem xét lại")).await.0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        w.revoke(&w.m, sid, Some("Thu hồi lần hai")).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(w.post_answer(&q, &w.d).await.0, StatusCode::CREATED);
    let kinds: Vec<(String, bool)> = w.logs().await.into_iter().map(|l| (l.0, l.2)).collect();
    assert_eq!(
        kinds,
        vec![
            ("silence".into(), false),
            ("silence".into(), false),
            ("suspend".into(), false),
            ("unsanction".into(), true)
        ]
    );
}

#[tokio::test]
async fn moderation_changes_and_modlog_are_atomic() {
    let Some(w) = world().await else { return };
    let q = w.ask(&w.a, "Câu hỏi để thử tính nguyên tử").await;
    // Trigger làm mọi INSERT vào modlog thất bại ⇒ toàn bộ hành động phải hoàn tác.
    sqlx::raw_sql("CREATE FUNCTION fail_modlog() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN RAISE EXCEPTION 'modlog down'; END $$;
                   CREATE TRIGGER fail_modlog BEFORE INSERT ON modlog FOR EACH ROW EXECUTE FUNCTION fail_modlog();")
        .execute(&w.e.seeder).await.unwrap();
    assert_eq!(
        w.modact(&w.m, "question", q, "hide", Some("Phải hoàn tác"))
            .await,
        StatusCode::INTERNAL_SERVER_ERROR
    );
    assert_eq!(
        w.qstatus(q).await,
        "open",
        "modlog lỗi ⇒ trạng thái không đổi"
    );
    let (st, _) = w
        .c(
            "POST",
            &format!("/api/communities/{}/sanctions", w.x),
            Some(&w.m),
            Some(json!({"user_id": w.b.id, "kind": "silence", "reason": "Phải hoàn tác"})),
        )
        .await;
    assert_eq!(st, StatusCode::INTERNAL_SERVER_ERROR);
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM user_sanctions")
        .fetch_one(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(n, 0, "án không được tạo khi modlog lỗi");
    let pending: i64 =
        sqlx::query_scalar("SELECT count(*) FROM outbox WHERE event_type='moderation.action'")
            .fetch_one(&w.e.seeder)
            .await
            .unwrap();
    assert_eq!(pending, 0, "không có sự kiện mồ côi");
    sqlx::raw_sql("DROP TRIGGER fail_modlog ON modlog; DROP FUNCTION fail_modlog();")
        .execute(&w.e.seeder)
        .await
        .unwrap();
    assert_eq!(
        w.modact(&w.m, "question", q, "hide", Some("Giờ thì được"))
            .await,
        StatusCode::NO_CONTENT
    );
    assert_eq!(w.logs().await.len(), 1);
    let _ = (&w.y, &w.ro);
}
