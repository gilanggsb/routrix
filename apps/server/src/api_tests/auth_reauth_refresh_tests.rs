use std::sync::Arc;

use axum::{
    body::Body,
    http::{
        Method, Request, StatusCode,
        header::{COOKIE, ORIGIN, SET_COOKIE},
    },
};
use tower::ServiceExt;

use crate::{
    api::ManualClock,
    auth::{CookieTransport, MIN_SESSION_LIFETIME_SECS},
};

use super::helpers::{
    PASSWORD, auth_config, authed_request, csrf_for, login, production_request,
    production_test_router,
};

#[tokio::test]
async fn production_refresh_rotates_renews_expired_session_and_revokes_on_replay_or_logout() {
    let clock = Arc::new(ManualClock::new(10_000));
    let config = auth_config(CookieTransport::LoopbackHttp);
    let refresh_lifetime = config.refresh_lifetime_secs();
    let router = production_test_router(config, clock.clone(), "127.0.0.1:3099");

    let login_res = login(&router, PASSWORD).await;
    assert_eq!(login_res.status(), StatusCode::OK);
    let set_cookies: Vec<String> = login_res
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .map(|value| value.to_str().unwrap().to_owned())
        .collect();
    assert_eq!(set_cookies.len(), 2);
    assert!(set_cookies[0].starts_with("routrix_session="));
    assert!(set_cookies[1].starts_with("routrix_refresh="));
    let session_1 = set_cookies[0].split(';').next().unwrap().to_owned();
    let refresh_1 = set_cookies[1].split(';').next().unwrap().to_owned();

    // Advance past session lifetime, before refresh lifetime.
    clock.set(10_000 + MIN_SESSION_LIFETIME_SECS);
    let expired_session_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/session")
                .header(COOKIE, &session_1)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(expired_session_res.status(), StatusCode::UNAUTHORIZED);
    let cleared_only_session: Vec<String> = expired_session_res
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .map(|value| value.to_str().unwrap().to_owned())
        .collect();
    assert_eq!(cleared_only_session.len(), 1);
    assert!(cleared_only_session[0].starts_with("routrix_session=;"));

    // Cross-origin refresh must fail without rotating.
    let mut cross_origin_refresh = production_request(Method::POST, "/api/auth/refresh", "");
    cross_origin_refresh
        .headers_mut()
        .insert(ORIGIN, "https://evil.invalid".parse().unwrap());
    cross_origin_refresh
        .headers_mut()
        .insert(COOKIE, refresh_1.parse().unwrap());
    assert_eq!(
        router
            .clone()
            .oneshot(cross_origin_refresh)
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    // Valid same-origin refresh succeeds and rotates both cookies.
    let mut refresh_req = production_request(Method::POST, "/api/auth/refresh", "");
    refresh_req
        .headers_mut()
        .insert(COOKIE, refresh_1.parse().unwrap());
    let refresh_res = router.clone().oneshot(refresh_req).await.unwrap();
    assert_eq!(refresh_res.status(), StatusCode::OK);
    let refreshed_cookies: Vec<String> = refresh_res
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .map(|value| value.to_str().unwrap().to_owned())
        .collect();
    assert_eq!(refreshed_cookies.len(), 2);
    let session_2 = refreshed_cookies[0].split(';').next().unwrap().to_owned();
    let refresh_2 = refreshed_cookies[1].split(';').next().unwrap().to_owned();
    assert_ne!(session_2, session_1);
    assert_ne!(refresh_2, refresh_1);

    assert_eq!(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/auth/session")
                    .header(COOKIE, &session_2)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    // Replaying the already-rotated refresh_1 must fail, clear both cookies, and revoke family.
    let mut replay_req = production_request(Method::POST, "/api/auth/refresh", "");
    replay_req
        .headers_mut()
        .insert(COOKIE, refresh_1.parse().unwrap());
    let replay_res = router.clone().oneshot(replay_req).await.unwrap();
    assert_eq!(replay_res.status(), StatusCode::UNAUTHORIZED);
    let replay_clears: Vec<String> = replay_res
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .map(|value| value.to_str().unwrap().to_owned())
        .collect();
    assert_eq!(replay_clears.len(), 2);

    assert_eq!(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/auth/session")
                    .header(COOKIE, &session_2)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );
    let mut stolen_follow = production_request(Method::POST, "/api/auth/refresh", "");
    stolen_follow
        .headers_mut()
        .insert(COOKIE, refresh_2.parse().unwrap());
    assert_eq!(
        router
            .clone()
            .oneshot(stolen_follow)
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    // Fresh login -> logout revokes refresh token too, and expired refresh token fails.
    let login2 = login(&router, PASSWORD).await;
    let login2_cookies: Vec<String> = login2
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .map(|value| value.to_str().unwrap().to_owned())
        .collect();
    let s3 = login2_cookies[0].split(';').next().unwrap().to_owned();
    let r3 = login2_cookies[1].split(';').next().unwrap().to_owned();
    let csrf3 = csrf_for(&router, &s3).await;
    let logout_req = authed_request(Method::POST, "/api/auth/logout", &s3, &csrf3, "");
    let logout_res = router.clone().oneshot(logout_req).await.unwrap();
    assert_eq!(logout_res.status(), StatusCode::OK);
    assert_eq!(logout_res.headers().get_all(SET_COOKIE).iter().count(), 2);

    let mut after_logout_refresh = production_request(Method::POST, "/api/auth/refresh", "");
    after_logout_refresh
        .headers_mut()
        .insert(COOKIE, r3.parse().unwrap());
    assert_eq!(
        router
            .clone()
            .oneshot(after_logout_refresh)
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    let login3 = login(&router, PASSWORD).await;
    let r4 = login3
        .headers()
        .get_all(SET_COOKIE)
        .iter()
        .nth(1)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    clock.set(10_000 + MIN_SESSION_LIFETIME_SECS + refresh_lifetime);
    let mut expired_refresh = production_request(Method::POST, "/api/auth/refresh", "");
    expired_refresh
        .headers_mut()
        .insert(COOKIE, r4.parse().unwrap());
    assert_eq!(
        router.oneshot(expired_refresh).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
}
