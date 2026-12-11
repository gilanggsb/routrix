use std::{net::SocketAddr, sync::Arc};

use axum::http::{
    Method, StatusCode,
    header::{COOKIE, ORIGIN, SET_COOKIE},
};
use tower::ServiceExt;

use crate::{
    api::{
        LOGIN_FAILURE_THRESHOLD, LOGIN_LOCKOUT_SECS, ManualClock, PBKDF2_MAX_CONCURRENCY,
        production_router_from_state,
    },
    auth::CookieTransport,
    shared::http::{CSRF_HEADER, production_state},
};

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, csrf_for, login, production_request,
    production_test_router, wait_for_peer_lock_references,
};

#[tokio::test]
async fn csrf_rejects_wrong_duplicate_and_cross_origin_before_body() {
    let clock = Arc::new(ManualClock::new(6_000));
    let router = production_test_router(
        auth_config(CookieTransport::LoopbackHttp),
        clock,
        "127.0.0.1:6000",
    );
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;

    let mut missing = production_request(Method::PUT, "/api/models/alias", "{");
    missing
        .headers_mut()
        .insert(COOKIE, cookie.parse().unwrap());
    assert_eq!(
        router.clone().oneshot(missing).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let wrong = authed_request(Method::PUT, "/api/models/alias", &cookie, "wrong", "{");
    assert_eq!(
        router.clone().oneshot(wrong).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let mut duplicate = authed_request(Method::PUT, "/api/models/alias", &cookie, &csrf, "{");
    duplicate
        .headers_mut()
        .append(CSRF_HEADER, csrf.parse().unwrap());
    assert_eq!(
        router.clone().oneshot(duplicate).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );

    let mut cross = authed_request(Method::PUT, "/api/models/alias", &cookie, &csrf, "{");
    cross
        .headers_mut()
        .insert(ORIGIN, "https://evil.test".parse().unwrap());
    assert_eq!(
        router.oneshot(cross).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn concurrent_failures_cannot_bypass_threshold() {
    let clock = Arc::new(ManualClock::new(7_000));
    let router = production_test_router(
        auth_config(CookieTransport::LoopbackHttp),
        clock,
        "127.0.0.1:7000",
    );
    let mut tasks = Vec::new();
    for _ in 0..LOGIN_FAILURE_THRESHOLD {
        let router = router.clone();
        tasks.push(tokio::spawn(async move {
            login(&router, "invalid").await.status()
        }));
    }
    let mut limited = 0;
    for task in tasks {
        if task.await.unwrap() == StatusCode::TOO_MANY_REQUESTS {
            limited += 1;
        }
    }
    assert!(limited >= 1);
    assert_eq!(
        login(&router, PASSWORD).await.status(),
        StatusCode::TOO_MANY_REQUESTS
    );
}

#[tokio::test]
async fn delayed_valid_attempt_after_threshold_is_denied_without_hashing() {
    let clock = Arc::new(ManualClock::new(7_500));
    let state = production_state(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        clock.clone(),
    );
    let peer = "127.0.0.1:7500".parse::<SocketAddr>().unwrap();
    let router = production_router_from_state(state.clone())
        .layer(axum::extract::connect_info::MockConnectInfo(peer));
    let lock = state.peer_login_lock(peer.ip()).unwrap();
    let held = lock.clone().lock_owned().await;
    let mut failures = Vec::new();
    for _ in 0..LOGIN_FAILURE_THRESHOLD {
        let router = router.clone();
        failures.push(tokio::spawn(async move {
            login(&router, "invalid").await.status()
        }));
        wait_for_peer_lock_references(&state, peer.ip(), failures.len() + 2).await;
    }
    let valid = {
        let router = router.clone();
        tokio::spawn(async move { login(&router, PASSWORD).await.status() })
    };
    wait_for_peer_lock_references(&state, peer.ip(), LOGIN_FAILURE_THRESHOLD as usize + 3).await;
    drop(held);

    let mut limited_failures = 0;
    for failure in failures {
        if failure.await.unwrap() == StatusCode::TOO_MANY_REQUESTS {
            limited_failures += 1;
        }
    }
    assert_eq!(limited_failures, 1);
    assert_eq!(valid.await.unwrap(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(state.blocking.available_permits(), PBKDF2_MAX_CONCURRENCY);
    clock.set(7_500 + LOGIN_LOCKOUT_SECS);
    assert_eq!(login(&router, PASSWORD).await.status(), StatusCode::OK);
    drop(lock);
    assert!(
        state
            .peer_login_locks
            .lock()
            .unwrap()
            .get(&peer.ip())
            .is_some_and(|lock| lock.upgrade().is_none())
    );
}

#[tokio::test]
async fn forwarded_and_host_headers_do_not_change_origin_or_peer_policy() {
    let clock = Arc::new(ManualClock::new(8_000));
    let router = production_test_router(
        auth_config(CookieTransport::LoopbackHttp),
        clock,
        "127.0.0.1:8000",
    );
    let mut valid = production_request(
        Method::POST,
        "/api/auth/login",
        &format!(r#"{{"password":"{PASSWORD}"}}"#),
    );
    valid
        .headers_mut()
        .insert("host", "evil.test".parse().unwrap());
    valid
        .headers_mut()
        .insert("forwarded", "for=203.0.113.1;proto=https".parse().unwrap());
    valid
        .headers_mut()
        .insert("x-forwarded-host", "evil.test".parse().unwrap());
    valid
        .headers_mut()
        .insert("x-forwarded-proto", "https".parse().unwrap());
    valid
        .headers_mut()
        .insert("x-forwarded-for", "203.0.113.2".parse().unwrap());
    valid
        .headers_mut()
        .insert("x-real-ip", "203.0.113.3".parse().unwrap());
    let response = router.clone().oneshot(valid).await.unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        !response
            .headers()
            .get(SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .contains("Secure")
    );

    let mut forged_origin = production_request(
        Method::POST,
        "/api/auth/login",
        &format!(r#"{{"password":"{PASSWORD}"}}"#),
    );
    forged_origin
        .headers_mut()
        .insert(ORIGIN, "https://evil.test".parse().unwrap());
    forged_origin
        .headers_mut()
        .insert("host", "localhost:20127".parse().unwrap());
    forged_origin
        .headers_mut()
        .insert("x-forwarded-proto", "http".parse().unwrap());
    assert_eq!(
        router.oneshot(forged_origin).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
}

#[tokio::test]
async fn production_login_rejects_at_global_pbkdf2_capacity_and_recovers() {
    let state = production_state(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Arc::new(ManualClock::new(8_500)),
    );
    let mut held = Vec::new();
    for _ in 0..PBKDF2_MAX_CONCURRENCY {
        held.push(state.blocking.clone().try_acquire_owned().unwrap());
    }
    assert_eq!(state.blocking.available_permits(), 0);

    let first_peer = production_router_from_state(state.clone()).layer(
        axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:8500".parse::<SocketAddr>().unwrap(),
        ),
    );
    let second_peer = production_router_from_state(state.clone()).layer(
        axum::extract::connect_info::MockConnectInfo(
            "127.0.0.2:8500".parse::<SocketAddr>().unwrap(),
        ),
    );
    for router in [&first_peer, &second_peer] {
        assert_eq!(
            login(router, PASSWORD).await.status(),
            StatusCode::TOO_MANY_REQUESTS
        );
    }

    drop(held);
    assert_eq!(state.blocking.available_permits(), PBKDF2_MAX_CONCURRENCY);
    assert_eq!(login(&first_peer, PASSWORD).await.status(), StatusCode::OK);
    assert_eq!(login(&second_peer, PASSWORD).await.status(), StatusCode::OK);
}
