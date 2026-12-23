#![allow(clippy::unwrap_used, clippy::expect_used)]
mod common;
use axum::{
    body::Body,
    http::{Request, StatusCode, header},
};
use common::*;
use sqlx::Executor;

#[tokio::test]
async fn health_and_request_id() {
    let Some(e) = setup().await else {
        eprintln!("SKIPPED sso tests: env not set");
        return;
    };
    let (st, h, b) = send(&e.app, get("/healthz", None)).await;
    assert_eq!((st, b.as_str()), (StatusCode::OK, "ok"));
    assert!(h.contains_key("x-request-id"));
    assert_eq!(send(&e.app, get("/readyz", None)).await.0, StatusCode::OK);
    assert_eq!(
        send(&e.app, get("/nope", None)).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        send(&e.app, get("/api/me", None)).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn full_login_me_logout_and_hashed_storage() {
    let Some(e) = setup().await else { return };
    let sess = login_ok(&e, ident(true)).await;
    let (st, _, b) = send(&e.app, get("/api/me", Some(&sess))).await;
    assert_eq!(st, StatusCode::OK);
    assert!(b.contains("Học viên Thử"));
    // DB không chứa token thô.
    let token = sess.trim_start_matches("__Host-community_session=");
    let raw: i64 =
        sqlx::query_scalar("SELECT count(*) FROM sessions WHERE encode(id_hash,'escape') = $1")
            .bind(token)
            .fetch_one(&e.seeder)
            .await
            .unwrap();
    assert_eq!(raw, 0);
    // Logout cần Origin.
    let no_origin = Request::builder()
        .method("POST")
        .uri("/api/logout")
        .header(header::COOKIE, &sess)
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&e.app, no_origin).await.0, StatusCode::FORBIDDEN);
    let evil = Request::builder()
        .method("POST")
        .uri("/api/logout")
        .header(header::COOKIE, &sess)
        .header("origin", "https://evil.test")
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&e.app, evil).await.0, StatusCode::FORBIDDEN);
    assert_eq!(
        send(&e.app, get("/api/me", Some(&sess))).await.0,
        StatusCode::OK,
        "still valid after rejected logout"
    );
    let ok = Request::builder()
        .method("POST")
        .uri("/api/logout")
        .header(header::COOKIE, &sess)
        .header("origin", ORIGIN)
        .body(Body::empty())
        .unwrap();
    assert_eq!(send(&e.app, ok).await.0, StatusCode::OK);
    assert_eq!(
        send(&e.app, get("/api/me", Some(&sess))).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn callback_rejections() {
    let Some(e) = setup().await else { return };
    // Không có cookie state.
    let (cookie, state, challenge, _) = begin(&e.app).await;
    let code = e.lms.issue_code(ident(true), &challenge);
    assert_eq!(
        send(
            &e.app,
            get(&format!("/auth/callback?code={code}&state={state}"), None)
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    // State sai.
    assert_eq!(
        send(
            &e.app,
            get(
                &format!("/auth/callback?code={code}&state=wrong"),
                Some(&cookie)
            )
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    // Code của nạn nhân + state/verifier của kẻ tấn công (login CSRF): verifier không khớp challenge.
    let (a_cookie, a_state, _, _) = begin(&e.app).await;
    assert_eq!(
        send(
            &e.app,
            get(
                &format!("/auth/callback?code={code}&state={a_state}"),
                Some(&a_cookie)
            )
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    // Code hết hạn.
    let (c2, s2, ch2, _) = begin(&e.app).await;
    let code2 = e.lms.issue_code(ident(true), &ch2);
    e.lms.age_codes(61);
    assert_eq!(
        send(
            &e.app,
            get(
                &format!("/auth/callback?code={code2}&state={s2}"),
                Some(&c2)
            )
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    // Code lạ.
    let (c3, s3, _, _) = begin(&e.app).await;
    assert_eq!(
        send(
            &e.app,
            get(
                &format!("/auth/callback?code=deadbeef&state={s3}"),
                Some(&c3)
            )
        )
        .await
        .0,
        StatusCode::BAD_REQUEST
    );
    // Không tạo session nào.
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM sessions")
        .fetch_one(&e.seeder)
        .await
        .unwrap();
    assert_eq!(n, 0);
}

#[tokio::test]
async fn code_is_single_use_on_success() {
    let Some(e) = setup().await else { return };
    let (cookie, state, challenge, _) = begin(&e.app).await;
    let code = e.lms.issue_code(ident(true), &challenge);
    let uri = format!("/auth/callback?code={code}&state={state}");
    assert_eq!(
        send(&e.app, get(&uri, Some(&cookie))).await.0,
        StatusCode::FOUND
    );
    assert_eq!(
        send(&e.app, get(&uri, Some(&cookie))).await.0,
        StatusCode::BAD_REQUEST
    );
    // Hai yêu cầu cùng lúc với cùng một mã: đúng một phiên.
    let (cookie, state, challenge, _) = begin(&e.app).await;
    let code = e.lms.issue_code(ident(true), &challenge);
    let uri = format!("/auth/callback?code={code}&state={state}");
    let (a, b) = tokio::join!(
        send(&e.app, get(&uri, Some(&cookie))),
        send(&e.app, get(&uri, Some(&cookie)))
    );
    let mut got = [a.0, b.0];
    got.sort();
    assert_eq!(got, [StatusCode::FOUND, StatusCode::BAD_REQUEST]);
}

#[tokio::test]
async fn inactive_lms_user_gets_no_session_and_revocation_works() {
    let Some(e) = setup().await else { return };
    let (cookie, state, challenge, _) = begin(&e.app).await;
    let code = e.lms.issue_code(ident(false), &challenge);
    assert_eq!(
        send(
            &e.app,
            get(
                &format!("/auth/callback?code={code}&state={state}"),
                Some(&cookie)
            )
        )
        .await
        .0,
        StatusCode::UNAUTHORIZED
    );
    // Người dùng đang có phiên bị khóa ở LMS (đồng bộ): phiên ngừng hợp lệ.
    let sess = login_ok(&e, ident(true)).await;
    assert_eq!(
        send(&e.app, get("/api/me", Some(&sess))).await.0,
        StatusCode::OK
    );
    e.seeder
        .execute("UPDATE users SET status='lms_disabled'")
        .await
        .unwrap();
    assert_eq!(
        send(&e.app, get("/api/me", Some(&sess))).await.0,
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn idle_and_absolute_expiry() {
    let Some(e) = setup().await else { return };
    let sess = login_ok(&e, ident(true)).await;
    e.seeder
        .execute("UPDATE sessions SET last_seen_at = now() - interval '61 minutes'")
        .await
        .unwrap();
    assert_eq!(
        send(&e.app, get("/api/me", Some(&sess))).await.0,
        StatusCode::UNAUTHORIZED,
        "idle"
    );
    let sess2 = login_ok(&e, ident(true)).await;
    e.seeder
        .execute("UPDATE sessions SET expires_at = now() - interval '1 second'")
        .await
        .unwrap();
    assert_eq!(
        send(&e.app, get("/api/me", Some(&sess2))).await.0,
        StatusCode::UNAUTHORIZED,
        "absolute"
    );
}

#[tokio::test]
async fn relogin_same_lms_user_reuses_account() {
    let Some(e) = setup().await else { return };
    let id = ident(true);
    login_ok(&e, id.clone()).await;
    login_ok(&e, id).await;
    let n: i64 = sqlx::query_scalar("SELECT count(*) FROM users")
        .fetch_one(&e.seeder)
        .await
        .unwrap();
    assert_eq!(n, 1);
}
