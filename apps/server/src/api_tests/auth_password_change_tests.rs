use std::{
    convert::Infallible, fs, net::SocketAddr, os::unix::fs::PermissionsExt, path::PathBuf,
    sync::Arc, time::Duration,
};

use axum::{
    Router,
    body::Body,
    http::{
        Method, Request, StatusCode,
        header::{CONTENT_TYPE, COOKIE, ORIGIN, SET_COOKIE},
    },
};
use bytes::Bytes;
use ring::rand::SystemRandom;
use tokio::sync::mpsc;
use tokio_stream::wrappers::ReceiverStream;
use tower::ServiceExt;

use crate::{
    api::{
        LOGIN_FAILURE_THRESHOLD, LOGIN_LOCKOUT_SECS, MAX_LOGIN_BODY_BYTES, ManualClock,
        production_router_from_state,
    },
    auth::{
        AuthConfig, CookieTransport, DEFAULT_PASSWORD, LEGACY_DEV_PASSWORD, MAX_SECRET_BYTES,
        MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS,
    },
    db::Database,
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
    shared::http::{
        CLI_TOKEN_HEADER, ProductionState, SEC_FETCH_SITE, production_state_with_persistence,
    },
};

use super::helpers::{
    CLI_TOKEN, ORIGIN_VALUE, authed_request, cookie_from, csrf_for, login, production_request,
    response_json, temp_test_dir,
};

type PasswordChangeSetup = (
    PathBuf,
    PathBuf,
    Arc<Database>,
    Arc<ManualClock>,
    Router,
    ProductionState,
);

async fn setup_password_change_router(
    prefix: &str,
    initial_password: &str,
    clock_secs: u64,
    peer: &str,
) -> PasswordChangeSetup {
    setup_password_change_router_with(prefix, initial_password, clock_secs, peer, false).await
}

async fn setup_password_change_router_with(
    prefix: &str,
    initial_password: &str,
    clock_secs: u64,
    peer: &str,
    require_change: bool,
) -> PasswordChangeSetup {
    let root = temp_test_dir(prefix);
    fs::create_dir_all(&root).unwrap();
    let auth_path = root.join("auth.json");
    AuthConfig::provision(
        &auth_path,
        initial_password.as_bytes(),
        CLI_TOKEN.as_bytes(),
        CookieTransport::LoopbackHttp,
        ORIGIN_VALUE,
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &SystemRandom::new(),
    )
    .unwrap();
    if require_change {
        AuthConfig::require_password_change(&auth_path).unwrap();
    }
    let config = AuthConfig::load(&auth_path).unwrap();
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [0x42u8; 32]).unwrap());
    let clock = Arc::new(ManualClock::new(clock_secs));
    let state = production_state_with_persistence(
        Some(config),
        Some(db.clone()),
        Some(keys),
        clock.clone(),
    )
    .with_auth_config_path(auth_path.clone());
    let router = production_router_from_state(state.clone()).layer(
        axum::extract::connect_info::MockConnectInfo(peer.parse::<SocketAddr>().unwrap()),
    );
    (root, auth_path, db, clock, router, state)
}

fn cookie_pair_from(response: &axum::response::Response) -> (String, String) {
    let cookies: Vec<String> = response
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .map(|value| {
            value
                .to_str()
                .unwrap()
                .split(';')
                .next()
                .unwrap()
                .to_owned()
        })
        .collect();
    assert_eq!(cookies.len(), 2);
    assert!(cookies[0].starts_with("routrix_session="));
    assert!(cookies[1].starts_with("routrix_refresh="));
    (cookies[0].clone(), cookies[1].clone())
}

#[tokio::test]
async fn default_password_gates_data_mutation_and_sse_until_changed_and_revokes_other_sessions() {
    let (root, _auth_path, db, _clock, router, _state) =
        setup_password_change_router("pw-gate", DEFAULT_PASSWORD, 20_000, "127.0.0.1:4101").await;

    // require-login reports defaultPassword: true before change.
    let req_login = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/settings/require-login")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(req_login.status(), StatusCode::OK);
    let req_login_json = response_json(req_login).await;
    assert_eq!(req_login_json["requireLogin"], true);
    assert_eq!(req_login_json["defaultPassword"], true);

    // Unauthenticated data request is still 401 (never leaks 403).
    let unauth_models = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/models")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth_models.status(), StatusCode::UNAUTHORIZED);

    // Log in two sessions and one disposable session to test logout exemption & cross-session revocation.
    let login1 = login(&router, DEFAULT_PASSWORD).await;
    assert_eq!(login1.status(), StatusCode::OK);
    let (session1, refresh1) = cookie_pair_from(&login1);

    let login2 = login(&router, DEFAULT_PASSWORD).await;
    assert_eq!(login2.status(), StatusCode::OK);
    let (session2, refresh2) = cookie_pair_from(&login2);

    let login3 = login(&router, DEFAULT_PASSWORD).await;
    assert_eq!(login3.status(), StatusCode::OK);
    let session3 = cookie_from(&login3);
    let csrf3 = csrf_for(&router, &session3).await;

    // Exempt routes work while on default password: session, csrf, refresh, logout.
    let sess_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/session")
                .header(COOKIE, &session1)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sess_res.status(), StatusCode::OK);

    let mut refresh_req = production_request(Method::POST, "/api/auth/refresh", "");
    refresh_req
        .headers_mut()
        .insert(COOKIE, refresh1.parse().unwrap());
    let refresh_res = router.clone().oneshot(refresh_req).await.unwrap();
    assert_eq!(refresh_res.status(), StatusCode::OK);
    let (session1_rotated, refresh1_rotated) = cookie_pair_from(&refresh_res);
    let csrf1_rotated = csrf_for(&router, &session1_rotated).await;

    let logout_res = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/auth/logout",
            &session3,
            &csrf3,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(logout_res.status(), StatusCode::OK);

    // Data route, SSE stream, and mutation route are blocked with 403 password_change_required,
    // without clearing the session cookie.
    for (method, uri, body) in [
        (Method::GET, "/api/models", None),
        (Method::GET, "/api/usage/stream", None),
        (
            Method::PUT,
            "/api/models/alias",
            Some(r#"{"alias":"fast","model":"openai/gpt-4o"}"#),
        ),
    ] {
        let req = match body {
            Some(payload) => {
                authed_request(method, uri, &session1_rotated, &csrf1_rotated, payload)
            }
            None => Request::builder()
                .method(method)
                .uri(uri)
                .header(COOKIE, &session1_rotated)
                .body(Body::empty())
                .unwrap(),
        };
        let res = router.clone().oneshot(req).await.unwrap();
        assert_eq!(
            res.status(),
            StatusCode::FORBIDDEN,
            "expected 403 for {uri}"
        );
        assert!(
            res.headers().get(SET_COOKIE).is_none(),
            "403 password_change_required must not clear cookies on {uri}"
        );
        let body_json = response_json(res).await;
        assert_eq!(body_json["error"], "password_change_required");
    }

    // /api/auth/reset-password stays absent.
    let reset_res = router
        .clone()
        .oneshot(production_request(
            Method::POST,
            "/api/auth/reset-password",
            "{}",
        ))
        .await
        .unwrap();
    assert_eq!(reset_res.status(), StatusCode::NOT_FOUND);

    // Change password via POST /api/auth/password.
    let new_password = "brand-new-strong-password";
    let change_res = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/auth/password",
            &session1_rotated,
            &csrf1_rotated,
            &format!(
                r#"{{"currentPassword":"{DEFAULT_PASSWORD}","newPassword":"{new_password}"}}"#
            ),
        ))
        .await
        .unwrap();
    assert_eq!(change_res.status(), StatusCode::OK);
    let (new_session, _new_refresh) = cookie_pair_from(&change_res);
    let change_json = response_json(change_res).await;
    assert_eq!(change_json["authenticated"], true);

    // Unblocked without restart.
    let req_login_after = response_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/settings/require-login")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(req_login_after["requireLogin"], true);
    assert_eq!(req_login_after["defaultPassword"], false);

    let new_csrf = csrf_for(&router, &new_session).await;
    let models_after = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/models")
                .header(COOKIE, &new_session)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(models_after.status(), StatusCode::OK);

    let sse_after = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/usage/stream")
                .header(COOKIE, &new_session)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sse_after.status(), StatusCode::OK);

    let mutation_after = router
        .clone()
        .oneshot(authed_request(
            Method::PUT,
            "/api/models/alias",
            &new_session,
            &new_csrf,
            r#"{"alias":"fast","model":"openai/gpt-4o"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(mutation_after.status(), StatusCode::OK);

    // Caller's old session & refresh cookies and other user's session & refresh cookies are revoked.
    for revoked_session in [&session1, &session1_rotated, &session2] {
        let res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/auth/session")
                    .header(COOKIE, revoked_session)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    }
    for revoked_refresh in [&refresh1_rotated, &refresh2] {
        let mut req = production_request(Method::POST, "/api/auth/refresh", "");
        req.headers_mut()
            .insert(COOKIE, revoked_refresh.parse().unwrap());
        let res = router.clone().oneshot(req).await.unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        assert!(
            res.headers().get(SET_COOKIE).is_none(),
            "a superseded refresh must not clear the newly issued cookies"
        );
    }

    // Old password cannot log in; new password can log in.
    assert_eq!(
        login(&router, DEFAULT_PASSWORD).await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(login(&router, new_password).await.status(), StatusCode::OK);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn legacy_dev_password_is_not_forced_to_change() {
    let (root, _auth_path, db, _clock, router, _state) =
        setup_password_change_router("pw-legacy", LEGACY_DEV_PASSWORD, 21_000, "127.0.0.1:4102")
            .await;

    let req_login = response_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/settings/require-login")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(req_login["requireLogin"], true);
    assert_eq!(req_login["defaultPassword"], false);

    let cookie = cookie_from(&login(&router, LEGACY_DEV_PASSWORD).await);
    let models_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/models")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(models_res.status(), StatusCode::OK);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn password_change_rejects_unauth_cli_token_csrf_and_bad_bodies() {
    let initial = "initial-strong-password";
    let (root, _auth_path, db, _clock, router, _state) =
        setup_password_change_router("pw-validation", initial, 22_000, "127.0.0.1:4103").await;

    // Unauthenticated & CLI-token-only requests are rejected with 401.
    let mut cli_only = production_request(
        Method::POST,
        "/api/auth/password",
        &format!(r#"{{"currentPassword":"{initial}","newPassword":"another-strong-password"}}"#),
    );
    cli_only
        .headers_mut()
        .insert(CLI_TOKEN_HEADER, CLI_TOKEN.parse().unwrap());
    assert_eq!(
        router.clone().oneshot(cli_only).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let cookie = cookie_from(&login(&router, initial).await);
    let csrf = csrf_for(&router, &cookie).await;

    // Missing/wrong CSRF or bad origin -> 401.
    let mut no_csrf = production_request(
        Method::POST,
        "/api/auth/password",
        &format!(r#"{{"currentPassword":"{initial}","newPassword":"another-strong-password"}}"#),
    );
    no_csrf
        .headers_mut()
        .insert(COOKIE, cookie.parse().unwrap());
    assert_eq!(
        router.clone().oneshot(no_csrf).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let wrong_csrf = authed_request(
        Method::POST,
        "/api/auth/password",
        &cookie,
        "wrong-csrf",
        &format!(r#"{{"currentPassword":"{initial}","newPassword":"another-strong-password"}}"#),
    );
    assert_eq!(
        router.clone().oneshot(wrong_csrf).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let mut bad_origin = authed_request(
        Method::POST,
        "/api/auth/password",
        &cookie,
        &csrf,
        &format!(r#"{{"currentPassword":"{initial}","newPassword":"another-strong-password"}}"#),
    );
    bad_origin
        .headers_mut()
        .insert(ORIGIN, "https://evil.test".parse().unwrap());
    assert_eq!(
        router.clone().oneshot(bad_origin).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let mut bad_fetch = authed_request(
        Method::POST,
        "/api/auth/password",
        &cookie,
        &csrf,
        &format!(r#"{{"currentPassword":"{initial}","newPassword":"another-strong-password"}}"#),
    );
    bad_fetch
        .headers_mut()
        .insert(SEC_FETCH_SITE, "cross-site".parse().unwrap());
    assert_eq!(
        router.clone().oneshot(bad_fetch).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    // Weak, default, reused, unknown key, duplicate key, missing key, malformed JSON -> 400.
    let too_long = "a".repeat(MAX_SECRET_BYTES + 1);
    for (label, body) in [
        ("malformed", "{".to_owned()),
        ("empty-obj", "{}".to_owned()),
        (
            "missing-new",
            format!(r#"{{"currentPassword":"{initial}"}}"#),
        ),
        (
            "unknown-key",
            format!(
                r#"{{"currentPassword":"{initial}","newPassword":"valid-new-password","extra":1}}"#
            ),
        ),
        (
            "duplicate-key",
            format!(
                r#"{{"currentPassword":"{initial}","newPassword":"valid-new-password","newPassword":"other-new-password"}}"#
            ),
        ),
        (
            "non-string",
            format!(r#"{{"currentPassword":"{initial}","newPassword":12345678}}"#),
        ),
        (
            "weak-short",
            format!(r#"{{"currentPassword":"{initial}","newPassword":"short"}}"#),
        ),
        (
            "too-long",
            format!(r#"{{"currentPassword":"{initial}","newPassword":"{too_long}"}}"#),
        ),
        (
            "default-new",
            format!(r#"{{"currentPassword":"{initial}","newPassword":"{DEFAULT_PASSWORD}"}}"#),
        ),
        (
            "legacy-default-new",
            format!(r#"{{"currentPassword":"{initial}","newPassword":"{LEGACY_DEV_PASSWORD}"}}"#),
        ),
        (
            "reuse-current",
            format!(r#"{{"currentPassword":"{initial}","newPassword":"{initial}"}}"#),
        ),
    ] {
        let res = router
            .clone()
            .oneshot(authed_request(
                Method::POST,
                "/api/auth/password",
                &cookie,
                &csrf,
                &body,
            ))
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::BAD_REQUEST,
            "expected 400 for case {label}"
        );
    }

    // Wrong Content-Type -> 400.
    let mut wrong_ct = authed_request(
        Method::POST,
        "/api/auth/password",
        &cookie,
        &csrf,
        &format!(r#"{{"currentPassword":"{initial}","newPassword":"valid-new-password"}}"#),
    );
    wrong_ct
        .headers_mut()
        .insert(CONTENT_TYPE, "text/plain".parse().unwrap());
    assert_eq!(
        router.clone().oneshot(wrong_ct).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );

    // Body over 8 KiB -> 413.
    let oversized = "x".repeat(MAX_LOGIN_BODY_BYTES + 1);
    assert_eq!(
        router
            .clone()
            .oneshot(authed_request(
                Method::POST,
                "/api/auth/password",
                &cookie,
                &csrf,
                &oversized,
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );

    // Keys in reversed order should succeed.
    let reversed_res = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/auth/password",
            &cookie,
            &csrf,
            &format!(r#"{{"newPassword":"valid-new-password","currentPassword":"{initial}"}}"#),
        ))
        .await
        .unwrap();
    assert_eq!(reversed_res.status(), StatusCode::OK);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn password_change_shares_login_rate_limiter_and_handles_write_failure() {
    let initial = DEFAULT_PASSWORD;
    let (root, auth_path, db, clock, router, _state) =
        setup_password_change_router("pw-limit", initial, 23_000, "127.0.0.1:4104").await;

    let cookie = cookie_from(&login(&router, initial).await);
    let csrf = csrf_for(&router, &cookie).await;

    // Trigger failures across password change (and verify shared lockout with login).
    for attempt in 1..=LOGIN_FAILURE_THRESHOLD {
        let res = router
            .clone()
            .oneshot(authed_request(
                Method::POST,
                "/api/auth/password",
                &cookie,
                &csrf,
                r#"{"currentPassword":"wrong-password","newPassword":"valid-new-password"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            if attempt == LOGIN_FAILURE_THRESHOLD {
                StatusCode::TOO_MANY_REQUESTS
            } else {
                StatusCode::UNAUTHORIZED
            }
        );
    }

    // Even with correct currentPassword (or login), locked IP returns 429.
    let locked_change = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/auth/password",
            &cookie,
            &csrf,
            &format!(r#"{{"currentPassword":"{initial}","newPassword":"valid-new-password"}}"#),
        ))
        .await
        .unwrap();
    assert_eq!(locked_change.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        login(&router, initial).await.status(),
        StatusCode::TOO_MANY_REQUESTS
    );

    // Advance past lockout. The lockout outlasts the session, so log in again.
    clock.set(23_000 + LOGIN_LOCKOUT_SECS);
    let cookie = cookie_from(&login(&router, initial).await);
    let csrf = csrf_for(&router, &cookie).await;

    // A read-only directory makes the atomic write fail.
    let original = fs::read(&auth_path).unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o500)).unwrap();
    let failed_write = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/auth/password",
            &cookie,
            &csrf,
            &format!(r#"{{"currentPassword":"{initial}","newPassword":"valid-new-password"}}"#),
        ))
        .await
        .unwrap();
    fs::set_permissions(&root, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(failed_write.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(fs::read(&auth_path).unwrap(), original);

    // Old password still logs in and defaultPassword flag remains true.
    assert_eq!(login(&router, initial).await.status(), StatusCode::OK);
    let req_login = response_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/settings/require-login")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(req_login["defaultPassword"], true);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn login_and_refresh_cannot_outlive_a_concurrent_password_change() {
    let initial = "initial-strong-password";
    let (root, auth_path, db, _clock, router, state) =
        setup_password_change_router("pw-race", initial, 24_000, "127.0.0.1:4105").await;
    let (_session, refresh) = cookie_pair_from(&login(&router, initial).await);

    // Hold the change lock, as a running password change does.
    let change_guard = state.password_change_lock.lock().await;
    let login_router = router.clone();
    let pending_login = tokio::spawn(async move { login(&login_router, initial).await });
    let mut refresh_req = production_request(Method::POST, "/api/auth/refresh", "");
    refresh_req
        .headers_mut()
        .insert(COOKIE, refresh.parse().unwrap());
    let pending_refresh = tokio::spawn(router.clone().oneshot(refresh_req));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!pending_login.is_finished());
    assert!(!pending_refresh.is_finished());

    // Finish the change: swap the config and revoke every session.
    let updated =
        AuthConfig::change_password(&auth_path, b"brand-new-password", &SystemRandom::new())
            .unwrap();
    state.swap_auth_config(updated, false).unwrap();
    state.active.lock().unwrap().clear();
    state.refresh_state.lock().unwrap().active_refresh.clear();
    drop(change_guard);

    assert_eq!(
        pending_login.await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(
        pending_refresh.await.unwrap().unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert!(state.active.lock().unwrap().is_empty());

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn stalled_password_change_body_does_not_block_login_or_refresh() {
    let initial = "initial-strong-password";
    let (root, _auth_path, db, _clock, router, _state) =
        setup_password_change_router("pw-stall", initial, 25_000, "127.0.0.1:4106").await;
    let (session, refresh) = cookie_pair_from(&login(&router, initial).await);
    let csrf = csrf_for(&router, &session).await;

    let (body_tx, body_rx) = mpsc::channel::<Result<Bytes, Infallible>>(1);
    let mut change_req = authed_request(Method::POST, "/api/auth/password", &session, &csrf, "");
    *change_req.body_mut() = Body::from_stream(ReceiverStream::new(body_rx));
    let pending_change = tokio::spawn(router.clone().oneshot(change_req));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!pending_change.is_finished());

    let mut refresh_req = production_request(Method::POST, "/api/auth/refresh", "");
    refresh_req
        .headers_mut()
        .insert(COOKIE, refresh.parse().unwrap());
    let refreshed =
        tokio::time::timeout(Duration::from_secs(10), router.clone().oneshot(refresh_req))
            .await
            .expect("refresh blocked by a stalled password change")
            .unwrap();
    assert_eq!(refreshed.status(), StatusCode::OK);
    // Same peer IP as the stalled request, so this also covers the peer lock.
    let logged_in = tokio::time::timeout(Duration::from_secs(10), login(&router, initial))
        .await
        .expect("login blocked by a stalled password change");
    assert_eq!(logged_in.status(), StatusCode::OK);

    // The refresh rotated the refresh token only; the caller's session stays active.
    body_tx
        .send(Ok(Bytes::from(format!(
            r#"{{"currentPassword":"{initial}","newPassword":"brand-new-password"}}"#
        ))))
        .await
        .unwrap();
    drop(body_tx);
    assert_eq!(
        pending_change.await.unwrap().unwrap().status(),
        StatusCode::OK
    );

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn login_with_legacy_pbkdf2_config_rewrites_it_as_argon2_v2() {
    let password = "legacy-strong-password";
    let (root, auth_path, db, _clock, router, state) =
        setup_password_change_router("pw-upgrade", password, 25_000, "127.0.0.1:4106").await;
    fs::remove_file(&auth_path).unwrap();
    AuthConfig::provision_legacy_pbkdf2_for_test(
        &auth_path,
        password.as_bytes(),
        CLI_TOKEN.as_bytes(),
        CookieTransport::LoopbackHttp,
        ORIGIN_VALUE,
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &SystemRandom::new(),
    )
    .unwrap();
    state
        .swap_auth_config(AuthConfig::load(&auth_path).unwrap(), false)
        .unwrap();
    assert_eq!(fs::read(&auth_path).unwrap()[8], 1);

    assert_eq!(
        login(&router, "wrong-password-here").await.status(),
        StatusCode::UNAUTHORIZED
    );
    assert_eq!(fs::read(&auth_path).unwrap()[8], 1);
    assert!(state.config().unwrap().password_needs_upgrade());

    assert_eq!(login(&router, password).await.status(), StatusCode::OK);
    assert_eq!(fs::read(&auth_path).unwrap()[8], 2);
    let live = state.config().unwrap();
    assert!(!live.password_needs_upgrade());
    assert!(live.verify_cli_token(CLI_TOKEN.as_bytes()).is_ok());
    assert!(
        AuthConfig::load(&auth_path)
            .unwrap()
            .verify_password(password.as_bytes())
            .is_ok()
    );

    assert_eq!(login(&router, password).await.status(), StatusCode::OK);
    assert_eq!(
        login(&router, "wrong-password-here").await.status(),
        StatusCode::UNAUTHORIZED
    );

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

async fn require_login_json(router: &Router) -> serde_json::Value {
    response_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/settings/require-login")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await
}

#[tokio::test]
async fn flagged_random_password_gates_dashboard_until_changed_without_default_hint() {
    let first_password = "Gx7kP2mQ9wRt4vLz8nHs3bYc";
    let (root, auth_path, _db, _clock, router, _state) = setup_password_change_router_with(
        "pw-flag-gate",
        first_password,
        21_000,
        "127.0.0.1:4111",
        true,
    )
    .await;

    // The login page must not suggest the well-known default password.
    let before = require_login_json(&router).await;
    assert_eq!(before["requireLogin"], true);
    assert_eq!(before["defaultPassword"], false);

    let login_res = login(&router, first_password).await;
    assert_eq!(login_res.status(), StatusCode::OK);
    let (session, _refresh) = cookie_pair_from(&login_res);
    let csrf = csrf_for(&router, &session).await;

    let blocked = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/models")
                .header(COOKIE, &session)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::FORBIDDEN);
    assert_eq!(
        response_json(blocked).await["error"],
        "password_change_required"
    );

    let new_password = "my-own-chosen-password";
    let change_res = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/auth/password",
            &session,
            &csrf,
            &format!(r#"{{"currentPassword":"{first_password}","newPassword":"{new_password}"}}"#),
        ))
        .await
        .unwrap();
    assert_eq!(change_res.status(), StatusCode::OK);
    let (new_session, _new_refresh) = cookie_pair_from(&change_res);

    let open = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/models")
                .header(COOKIE, &new_session)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(open.status(), StatusCode::OK);

    // The flag is cleared on disk too, so a restart stays unblocked.
    assert!(
        !AuthConfig::load(&auth_path)
            .unwrap()
            .password_change_required()
    );
    assert_eq!(require_login_json(&router).await["defaultPassword"], false);
    fs::remove_dir_all(root).ok();
}
