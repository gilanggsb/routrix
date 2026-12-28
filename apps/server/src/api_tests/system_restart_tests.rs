use std::sync::Arc;

use axum::{
    Router,
    body::Body,
    extract::connect_info::MockConnectInfo,
    http::{Method, Request, StatusCode},
};
use tower::ServiceExt;

use crate::{
    api::{ManualClock, REAUTH_PASSWORD_HEADER, production_router_from_state},
    auth::CookieTransport,
    features::system::RestartController,
    shared::{
        console_log::console_log,
        http::{CSRF_HEADER, production_state},
    },
};

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, csrf_for, login, production_request,
};

const URI: &str = "/api/system/restart";

fn router(controller: Option<Arc<RestartController>>) -> Router {
    let clock = Arc::new(ManualClock::new(10_000));
    let mut state = production_state(Some(auth_config(CookieTransport::LoopbackHttp)), clock);
    if let Some(controller) = controller {
        state = state.with_restart(controller);
    }
    production_router_from_state(state).layer(MockConnectInfo(
        "127.0.0.1:3010".parse::<std::net::SocketAddr>().unwrap(),
    ))
}

async fn session(router: &Router) -> (String, String) {
    let response = login(router, PASSWORD).await;
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = cookie_from(&response);
    let csrf = csrf_for(router, &cookie).await;
    (cookie, csrf)
}

fn restart_request(cookie: &str, csrf: &str, password: Option<&str>) -> Request<Body> {
    let mut request = authed_request(Method::POST, URI, cookie, csrf, "");
    if let Some(password) = password {
        request
            .headers_mut()
            .insert(REAUTH_PASSWORD_HEADER, password.parse().unwrap());
    }
    request
}

async fn status(router: &Router, request: Request<Body>) -> StatusCode {
    router.clone().oneshot(request).await.unwrap().status()
}

#[tokio::test]
async fn restart_needs_a_session() {
    let controller = RestartController::new();
    let router = router(Some(controller.clone()));
    let mut request = production_request(Method::POST, URI, "");
    request
        .headers_mut()
        .insert(REAUTH_PASSWORD_HEADER, PASSWORD.parse().unwrap());
    assert_eq!(status(&router, request).await, StatusCode::UNAUTHORIZED);
    assert_eq!(controller.accepted_count(), 0);
}

#[tokio::test]
async fn restart_needs_csrf_and_origin() {
    let controller = RestartController::new();
    let router = router(Some(controller.clone()));
    let (cookie, csrf) = session(&router).await;

    let mut no_csrf = restart_request(&cookie, &csrf, Some(PASSWORD));
    no_csrf.headers_mut().remove(CSRF_HEADER);
    let mut no_origin = restart_request(&cookie, &csrf, Some(PASSWORD));
    no_origin.headers_mut().remove("origin");
    let mut foreign_origin = restart_request(&cookie, &csrf, Some(PASSWORD));
    foreign_origin
        .headers_mut()
        .insert("origin", "http://evil.example".parse().unwrap());
    // The shared mutation guard answers 401 for a missing CSRF token or a bad Origin.
    for request in [no_csrf, no_origin, foreign_origin] {
        assert_eq!(status(&router, request).await, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(controller.accepted_count(), 0);
}

#[tokio::test]
async fn restart_needs_the_right_password() {
    let controller = RestartController::new();
    let router = router(Some(controller.clone()));
    let (cookie, csrf) = session(&router).await;
    for password in [None, Some("wrong-password")] {
        assert_eq!(
            status(&router, restart_request(&cookie, &csrf, password)).await,
            StatusCode::UNAUTHORIZED
        );
    }
    assert_eq!(controller.accepted_count(), 0);
}

#[tokio::test]
async fn good_request_is_accepted_once_and_logged() {
    let controller = RestartController::new();
    let router = router(Some(controller.clone()));
    let (cookie, csrf) = session(&router).await;
    assert_eq!(
        status(&router, restart_request(&cookie, &csrf, Some(PASSWORD))).await,
        StatusCode::ACCEPTED
    );
    assert_eq!(controller.accepted_count(), 1);
    assert!(
        console_log()
            .snapshot()
            .iter()
            .any(|entry| entry.message.contains("restart requested from Settings"))
    );
    // The serve loop is told once.
    tokio::time::timeout(std::time::Duration::from_secs(1), controller.requested())
        .await
        .expect("restart signal");

    // A second restart while one is pending is a conflict and does not signal again.
    assert_eq!(
        status(&router, restart_request(&cookie, &csrf, Some(PASSWORD))).await,
        StatusCode::CONFLICT
    );
    assert_eq!(controller.accepted_count(), 1);
}

#[tokio::test]
async fn restart_without_a_controller_is_not_implemented() {
    let router = router(None);
    let (cookie, csrf) = session(&router).await;
    assert_eq!(
        status(&router, restart_request(&cookie, &csrf, Some(PASSWORD))).await,
        StatusCode::NOT_IMPLEMENTED
    );
}
