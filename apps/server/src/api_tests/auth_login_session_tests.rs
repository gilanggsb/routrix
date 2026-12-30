use std::sync::Arc;

use axum::{
    body::Body,
    http::{
        Method, Request, StatusCode,
        header::{CONTENT_TYPE, COOKIE, ORIGIN, SET_COOKIE},
    },
};
use tower::ServiceExt;

use crate::{
    api::{
        LOGIN_FAILURE_THRESHOLD, MAX_LOGIN_BODY_BYTES, ManualClock, PBKDF2_MAX_CONCURRENCY,
        production_router_with_mock_peer,
    },
    auth::{CookieTransport, MIN_SESSION_LIFETIME_SECS},
    shared::http::SEC_FETCH_SITE,
};

use super::helpers::{
    ORIGIN_VALUE, PASSWORD, auth_config, login, production_request, production_test_router,
};

#[tokio::test]
async fn production_unavailable_precedes_malformed_login_body() {
    let request = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/login")
        .body(Body::from("{"))
        .unwrap();
    let response = production_router_with_mock_peer(
        None,
        Arc::new(ManualClock::new(1_000)),
        "127.0.0.1:3000".parse().unwrap(),
    )
    .oneshot(request)
    .await
    .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}

#[test]
fn production_limits_are_explicit() {
    const {
        assert!(MAX_LOGIN_BODY_BYTES <= 8 * 1024);
        assert!(LOGIN_FAILURE_THRESHOLD > 1);
        assert!(PBKDF2_MAX_CONCURRENCY > 0);
    }
}

#[tokio::test]
async fn production_login_rejects_origin_fetch_site_body_and_accepts_valid() {
    let clock = Arc::new(ManualClock::new(1_000));
    let router = production_test_router(
        auth_config(CookieTransport::LoopbackHttp),
        clock,
        "127.0.0.1:3001",
    );
    for origin in [None, Some("null"), Some("https://evil.test")] {
        let mut request = Request::builder()
            .method(Method::POST)
            .uri("/api/auth/login")
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(format!(r#"{{"password":"{PASSWORD}"}}"#)))
            .unwrap();
        if let Some(origin) = origin {
            request
                .headers_mut()
                .insert(ORIGIN, origin.parse().unwrap());
        }
        assert_eq!(
            router.clone().oneshot(request).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }
    let mut duplicate = production_request(
        Method::POST,
        "/api/auth/login",
        &format!(r#"{{"password":"{PASSWORD}"}}"#),
    );
    duplicate
        .headers_mut()
        .append(ORIGIN, ORIGIN_VALUE.parse().unwrap());
    assert_eq!(
        router.clone().oneshot(duplicate).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let mut missing_fetch = production_request(
        Method::POST,
        "/api/auth/login",
        &format!(r#"{{"password":"{PASSWORD}"}}"#),
    );
    missing_fetch.headers_mut().remove(SEC_FETCH_SITE);
    assert_eq!(
        router
            .clone()
            .oneshot(missing_fetch)
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let mut duplicate_fetch = production_request(
        Method::POST,
        "/api/auth/login",
        &format!(r#"{{"password":"{PASSWORD}"}}"#),
    );
    duplicate_fetch
        .headers_mut()
        .append(SEC_FETCH_SITE, "same-origin".parse().unwrap());
    assert_eq!(
        router
            .clone()
            .oneshot(duplicate_fetch)
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    for fetch in ["cross-site", "same-site", "none", "invalid"] {
        let mut request = production_request(
            Method::POST,
            "/api/auth/login",
            &format!(r#"{{"password":"{PASSWORD}"}}"#),
        );
        request
            .headers_mut()
            .insert(SEC_FETCH_SITE, fetch.parse().unwrap());
        assert_eq!(
            router.clone().oneshot(request).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }
    for (case, body) in [
        "{",
        "{}",
        r#"{"password":1}"#,
        r#"{"password":"x","extra":1}"#,
        r#"{"password":"synthetic-password","password":"invalid"}"#,
        r#"{"password":"invalid","password":"synthetic-password"}"#,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            router
                .clone()
                .oneshot(production_request(Method::POST, "/api/auth/login", body))
                .await
                .unwrap()
                .status(),
            StatusCode::BAD_REQUEST,
            "invalid login body case {case}"
        );
    }
    assert!(
        router
            .clone()
            .oneshot(production_request(
                Method::POST,
                "/api/auth/login",
                r#"{"password":"invalid"}"#,
            ))
            .await
            .unwrap()
            .status()
            == StatusCode::UNAUTHORIZED
    );
    let oversized = "x".repeat(MAX_LOGIN_BODY_BYTES + 1);
    assert_eq!(
        router
            .clone()
            .oneshot(production_request(
                Method::POST,
                "/api/auth/login",
                &oversized
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::PAYLOAD_TOO_LARGE
    );
    assert_eq!(
        login(&router, "invalid").await.status(),
        StatusCode::UNAUTHORIZED
    );
    let response = login(&router, PASSWORD).await;
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = response
        .headers()
        .get(SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(cookie.contains("routrix_session="));
    assert!(cookie.contains("HttpOnly; SameSite=Lax"));
    assert!(!cookie.contains("Secure"));
}

#[tokio::test]
async fn malformed_alias_path_is_rejected_only_after_config_and_auth() {
    let malformed_uri = "/api/models/alias/%FF";
    let unavailable = production_router_with_mock_peer(
        None,
        Arc::new(ManualClock::new(1_500)),
        "127.0.0.1:3002".parse().unwrap(),
    );
    let response = unavailable
        .oneshot(
            Request::builder()
                .uri(malformed_uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

    let configured = production_test_router(
        auth_config(CookieTransport::LoopbackHttp),
        Arc::new(ManualClock::new(1_500)),
        "127.0.0.1:3002",
    );
    let response = configured
        .oneshot(
            Request::builder()
                .uri(malformed_uri)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn production_https_cookie_and_expiry_clear_are_exact_mode() {
    let clock = Arc::new(ManualClock::new(3_000));
    let router = production_test_router(
        auth_config(CookieTransport::Https),
        clock.clone(),
        "127.0.0.1:3003",
    );
    let mut request = Request::builder()
        .method(Method::POST)
        .uri("/api/auth/login")
        .header(CONTENT_TYPE, "application/json")
        .header(ORIGIN, "https://localhost:20127")
        .body(Body::from(format!(r#"{{"password":"{PASSWORD}"}}"#)))
        .unwrap();
    request
        .headers_mut()
        .insert(SEC_FETCH_SITE, "same-origin".parse().unwrap());
    let response = router.clone().oneshot(request).await.unwrap();
    let set_cookie = response
        .headers()
        .get(SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap();
    assert!(set_cookie.starts_with("__Host-routrix_session="));
    assert!(set_cookie.ends_with("; Secure"));
    let cookie = set_cookie.split(';').next().unwrap().to_owned();
    clock.set(3_000 + MIN_SESSION_LIFETIME_SECS);
    let response = router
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
    let clear = response
        .headers()
        .get(SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap();
    assert_eq!(
        clear,
        "__Host-routrix_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure"
    );
}
