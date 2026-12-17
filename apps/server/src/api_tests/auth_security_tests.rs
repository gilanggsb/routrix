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

fn forwarded_router(state: &crate::shared::http::ProductionState, peer: &str) -> axum::Router {
    production_router_from_state(state.clone()).layer(axum::extract::connect_info::MockConnectInfo(
        peer.parse::<SocketAddr>().unwrap(),
    ))
}

async fn failed_login_from(router: &axum::Router, cf_ip: Option<&str>) -> StatusCode {
    let mut request =
        production_request(Method::POST, "/api/auth/login", r#"{"password":"invalid"}"#);
    if let Some(ip) = cf_ip {
        request
            .headers_mut()
            .insert("cf-connecting-ip", ip.parse().unwrap());
    }
    router.clone().oneshot(request).await.unwrap().status()
}

async fn lock_out(router: &axum::Router, cf_ip: Option<&str>) {
    for _ in 0..LOGIN_FAILURE_THRESHOLD {
        failed_login_from(router, cf_ip).await;
    }
}

#[test]
fn resolve_client_ip_trusts_header_only_with_flag_and_loopback_peer() {
    use crate::shared::http::state::resolve_client_ip;
    use axum::http::{HeaderMap, HeaderValue};
    let header = |value: &str| {
        let mut headers = HeaderMap::new();
        headers.insert("cf-connecting-ip", HeaderValue::from_str(value).unwrap());
        headers
    };
    let ip = |value: &str| value.parse::<std::net::IpAddr>().unwrap();
    let client = header("203.0.113.7");
    // Flag off: header ignored.
    assert_eq!(
        resolve_client_ip(false, ip("127.0.0.1"), &client),
        ip("127.0.0.1")
    );
    // Flag on, non-loopback peer: header ignored.
    assert_eq!(
        resolve_client_ip(true, ip("198.51.100.1"), &client),
        ip("198.51.100.1")
    );
    assert_eq!(
        resolve_client_ip(true, ip("10.0.0.5"), &client),
        ip("10.0.0.5")
    );
    // Flag on, loopback peer: header used.
    for peer in ["127.0.0.1", "127.9.9.9", "::1", "::ffff:127.0.0.1"] {
        assert_eq!(
            resolve_client_ip(true, ip(peer), &client),
            ip("203.0.113.7")
        );
    }
    assert_eq!(
        resolve_client_ip(true, ip("127.0.0.1"), &header("2001:db8::1")),
        ip("2001:db8::1")
    );
    // Invalid or missing header falls back to the peer.
    for bad in ["not-an-ip", "203.0.113.7, 1.1.1.1", ""] {
        assert_eq!(
            resolve_client_ip(true, ip("127.0.0.1"), &header(bad)),
            ip("127.0.0.1")
        );
    }
    assert_eq!(
        resolve_client_ip(true, ip("127.0.0.1"), &HeaderMap::new()),
        ip("127.0.0.1")
    );
}

#[tokio::test]
async fn cf_connecting_ip_is_ignored_without_flag() {
    let clock = Arc::new(ManualClock::new(6_000));
    let state = production_state(Some(auth_config(CookieTransport::LoopbackHttp)), clock);
    let router = forwarded_router(&state, "127.0.0.1:6000");
    // Rotating the header must not dodge the lockout.
    for attempt in 0..LOGIN_FAILURE_THRESHOLD {
        failed_login_from(&router, Some(&format!("203.0.113.{attempt}"))).await;
    }
    assert_eq!(
        failed_login_from(&router, Some("198.51.100.1")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn cf_connecting_ip_is_ignored_for_non_loopback_peer_even_with_flag() {
    let clock = Arc::new(ManualClock::new(6_100));
    let state = production_state(Some(auth_config(CookieTransport::LoopbackHttp)), clock)
        .with_trust_cf_connecting_ip(true);
    let router = forwarded_router(&state, "198.51.100.20:6100");
    for attempt in 0..LOGIN_FAILURE_THRESHOLD {
        failed_login_from(&router, Some(&format!("203.0.113.{attempt}"))).await;
    }
    assert_eq!(
        failed_login_from(&router, Some("198.51.100.1")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn cf_connecting_ip_separates_lockout_per_forwarded_client() {
    let clock = Arc::new(ManualClock::new(6_200));
    let state = production_state(Some(auth_config(CookieTransport::LoopbackHttp)), clock)
        .with_trust_cf_connecting_ip(true);
    let router = forwarded_router(&state, "127.0.0.1:6200");
    lock_out(&router, Some("203.0.113.1")).await;
    assert_eq!(
        failed_login_from(&router, Some("203.0.113.1")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    // A different forwarded client is not locked, and can log in.
    let mut request = production_request(
        Method::POST,
        "/api/auth/login",
        &format!(r#"{{"password":"{PASSWORD}"}}"#),
    );
    request
        .headers_mut()
        .insert("cf-connecting-ip", "203.0.113.2".parse().unwrap());
    assert_eq!(
        router.clone().oneshot(request).await.unwrap().status(),
        StatusCode::OK
    );
}

#[tokio::test]
async fn invalid_cf_connecting_ip_falls_back_to_peer() {
    let clock = Arc::new(ManualClock::new(6_300));
    let state = production_state(Some(auth_config(CookieTransport::LoopbackHttp)), clock)
        .with_trust_cf_connecting_ip(true);
    let router = forwarded_router(&state, "127.0.0.1:6300");
    lock_out(&router, Some("garbage")).await;
    // The peer bucket is locked: missing header and another invalid one share it.
    assert_eq!(
        failed_login_from(&router, None).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    assert_eq!(
        failed_login_from(&router, Some("also bad")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    // A valid forwarded client is separate from the locked peer.
    assert_eq!(
        failed_login_from(&router, Some("203.0.113.50")).await,
        StatusCode::UNAUTHORIZED
    );
}

async fn failed_login_forwarded_for(router: &axum::Router, xff: Option<&str>) -> StatusCode {
    let mut request =
        production_request(Method::POST, "/api/auth/login", r#"{"password":"invalid"}"#);
    if let Some(value) = xff {
        request
            .headers_mut()
            .insert("x-forwarded-for", value.parse().unwrap());
    }
    router.clone().oneshot(request).await.unwrap().status()
}

fn trusted_proxy_state(clock_secs: u64, proxies: &str) -> crate::shared::http::ProductionState {
    production_state(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Arc::new(ManualClock::new(clock_secs)),
    )
    .with_trusted_proxies(crate::shared::http::TrustedProxies::parse(proxies).unwrap())
}

#[tokio::test]
async fn trusted_proxy_separates_lockout_per_forwarded_client() {
    let state = trusted_proxy_state(6_400, "172.16.0.0/12");
    let router = forwarded_router(&state, "172.18.0.2:6400");
    for _ in 0..LOGIN_FAILURE_THRESHOLD {
        failed_login_forwarded_for(&router, Some("203.0.113.1")).await;
    }
    assert_eq!(
        failed_login_forwarded_for(&router, Some("203.0.113.1")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
    // Another visitor behind the same proxy is not locked out.
    assert_eq!(
        failed_login_forwarded_for(&router, Some("203.0.113.2")).await,
        StatusCode::UNAUTHORIZED
    );
    // A spoofed left-most entry does not change the client the proxy saw.
    assert_eq!(
        failed_login_forwarded_for(&router, Some("198.51.100.9, 203.0.113.1")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn forwarded_for_is_ignored_from_untrusted_peer() {
    let state = trusted_proxy_state(6_500, "172.16.0.0/12");
    let router = forwarded_router(&state, "198.51.100.30:6500");
    // Rotating the header from a peer that is not a trusted proxy must not dodge the lockout.
    for attempt in 0..LOGIN_FAILURE_THRESHOLD {
        failed_login_forwarded_for(&router, Some(&format!("203.0.113.{attempt}"))).await;
    }
    assert_eq!(
        failed_login_forwarded_for(&router, Some("192.0.2.1")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn forwarded_for_is_ignored_without_trusted_proxy() {
    let state = production_state(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Arc::new(ManualClock::new(6_600)),
    );
    let router = forwarded_router(&state, "172.18.0.2:6600");
    for attempt in 0..LOGIN_FAILURE_THRESHOLD {
        failed_login_forwarded_for(&router, Some(&format!("203.0.113.{attempt}"))).await;
    }
    assert_eq!(
        failed_login_forwarded_for(&router, Some("192.0.2.1")).await,
        StatusCode::TOO_MANY_REQUESTS
    );
}
