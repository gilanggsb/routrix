use std::{net::SocketAddr, sync::Arc};

use axum::{
    body::Body,
    http::{
        Method, Request, StatusCode,
        header::{COOKIE, ORIGIN, SET_COOKIE},
    },
};
use tower::ServiceExt;

use crate::{
    api::{LOGIN_FAILURE_THRESHOLD, LOGIN_LOCKOUT_SECS, ManualClock, production_router_from_state},
    auth::CookieTransport,
    shared::http::production_state,
};

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, csrf_for, login, production_request,
    production_test_router,
};

#[tokio::test]
async fn production_session_csrf_mutation_logout_and_runtime_isolation() {
    let clock = Arc::new(ManualClock::new(2_000));
    let router = production_test_router(
        auth_config(CookieTransport::LoopbackHttp),
        clock.clone(),
        "127.0.0.1:3002",
    );
    assert_eq!(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/auth/session")
                    .body(Body::empty())
                    .unwrap()
            )
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let login_response = login(&router, PASSWORD).await;
    let cookie = cookie_from(&login_response);
    let csrf = csrf_for(&router, &cookie).await;

    let mut malformed = production_request(Method::PUT, "/api/models/alias", "{");
    malformed
        .headers_mut()
        .insert(COOKIE, cookie.parse().unwrap());
    assert_eq!(
        router.clone().oneshot(malformed).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let valid = authed_request(
        Method::PUT,
        "/api/models/alias",
        &cookie,
        &csrf,
        r#"{"alias":"fast","model":"m"}"#,
    );
    assert_eq!(
        router.clone().oneshot(valid).await.unwrap().status(),
        StatusCode::OK
    );

    let mut get_alias = Request::builder()
        .uri("/api/models/alias/fast")
        .body(Body::empty())
        .unwrap();
    get_alias
        .headers_mut()
        .insert(COOKIE, cookie.parse().unwrap());
    assert_eq!(
        router.clone().oneshot(get_alias).await.unwrap().status(),
        StatusCode::OK
    );

    let mut rejected_logout =
        authed_request(Method::POST, "/api/auth/logout", &cookie, "wrong", "");
    rejected_logout
        .headers_mut()
        .insert(ORIGIN, "https://evil.test".parse().unwrap());
    let response = router.clone().oneshot(rejected_logout).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(response.headers().get(SET_COOKIE).is_none());
    let still_authenticated = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/session")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(still_authenticated.status(), StatusCode::OK);

    let logout = authed_request(Method::POST, "/api/auth/logout", &cookie, &csrf, "");
    let response = router.clone().oneshot(logout).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        response
            .headers()
            .get(SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .contains("Max-Age=0")
    );

    let replay = Request::builder()
        .uri("/api/auth/session")
        .header(COOKIE, &cookie)
        .body(Body::empty())
        .unwrap();
    let response = router.clone().oneshot(replay).await.unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(response.headers().get(SET_COOKIE).is_some());

    let other = production_test_router(
        auth_config(CookieTransport::LoopbackHttp),
        clock,
        "127.0.0.1:3002",
    );
    let old = Request::builder()
        .uri("/api/auth/session")
        .header(COOKIE, cookie)
        .body(Body::empty())
        .unwrap();
    assert_eq!(
        other.oneshot(old).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn limiter_uses_peer_only_has_boundary_reset_and_isolation() {
    let clock = Arc::new(ManualClock::new(4_000));
    let state = production_state(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        clock.clone(),
    );
    let first = production_router_from_state(state.clone()).layer(
        axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:4000".parse::<SocketAddr>().unwrap(),
        ),
    );
    for attempt in 1..=LOGIN_FAILURE_THRESHOLD {
        let mut request =
            production_request(Method::POST, "/api/auth/login", r#"{"password":"invalid"}"#);
        request
            .headers_mut()
            .insert("x-forwarded-for", "203.0.113.9".parse().unwrap());
        request
            .headers_mut()
            .insert("x-real-ip", "203.0.113.8".parse().unwrap());
        let status = first.clone().oneshot(request).await.unwrap().status();
        assert_eq!(
            status,
            if attempt == LOGIN_FAILURE_THRESHOLD {
                StatusCode::TOO_MANY_REQUESTS
            } else {
                StatusCode::UNAUTHORIZED
            }
        );
    }
    assert_eq!(
        login(&first, PASSWORD).await.status(),
        StatusCode::TOO_MANY_REQUESTS
    );
    let isolated = production_router_from_state(state.clone()).layer(
        axum::extract::connect_info::MockConnectInfo(
            "127.0.0.2:4000".parse::<SocketAddr>().unwrap(),
        ),
    );
    assert_eq!(login(&isolated, PASSWORD).await.status(), StatusCode::OK);
    clock.set(4_000 + LOGIN_LOCKOUT_SECS);
    assert_eq!(login(&first, PASSWORD).await.status(), StatusCode::OK);
}

#[tokio::test]
async fn tampered_duplicate_and_wrong_key_sessions_are_denied_and_cleared() {
    let clock = Arc::new(ManualClock::new(5_000));
    let config = auth_config(CookieTransport::LoopbackHttp);
    let router = production_test_router(config.clone(), clock.clone(), "127.0.0.1:5000");
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let mut tampered = cookie.clone().into_bytes();
    let last = tampered.len() - 1;
    tampered[last] = if tampered[last] == b'a' { b'b' } else { b'a' };
    let tampered = String::from_utf8(tampered).unwrap();
    for supplied in [tampered, format!("{cookie}; {cookie}")] {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/auth/session")
                    .header(COOKIE, supplied)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(response.headers().get(SET_COOKIE).is_some());
    }
    let restarted = production_test_router(config, clock.clone(), "127.0.0.1:5000");
    let response = restarted
        .oneshot(
            Request::builder()
                .uri("/api/auth/session")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(response.headers().get(SET_COOKIE).is_some());

    let wrong_key = production_test_router(
        auth_config(CookieTransport::LoopbackHttp),
        clock,
        "127.0.0.1:5000",
    );
    let response = wrong_key
        .oneshot(
            Request::builder()
                .uri("/api/auth/session")
                .header(COOKIE, cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    assert!(response.headers().get(SET_COOKIE).is_some());
}
