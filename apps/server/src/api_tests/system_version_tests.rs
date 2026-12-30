use axum::{
    Router,
    body::{Body, to_bytes},
    extract::connect_info::MockConnectInfo,
    http::{Method, Request, StatusCode},
};
use serde_json::{Value, json};
use std::sync::Arc;
use tower::ServiceExt;

use crate::{
    api::{ManualClock, production_router_from_state},
    auth::CookieTransport,
    shared::http::production_state,
};

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, csrf_for, login, production_request,
};

const URI: &str = "/api/system/version";

fn router() -> Router {
    let clock = Arc::new(ManualClock::new(10_000));
    let state = production_state(Some(auth_config(CookieTransport::LoopbackHttp)), clock);
    production_router_from_state(state).layer(MockConnectInfo(
        "127.0.0.1:3010".parse::<std::net::SocketAddr>().unwrap(),
    ))
}

async fn send(router: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap())
}

#[tokio::test]
async fn version_needs_a_session() {
    let (status, body) = send(&router(), production_request(Method::GET, URI, "")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);
    assert!(body.get("channel").is_none());
}

#[tokio::test]
async fn version_of_a_build_without_build_args_is_local() {
    let router = router();
    let response = login(&router, PASSWORD).await;
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = cookie_from(&response);
    let csrf = csrf_for(&router, &cookie).await;

    let request = authed_request(Method::GET, URI, &cookie, &csrf, "");
    let (status, body) = send(&router, request).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        body,
        json!({ "version": null, "commit": null, "channel": "local" })
    );
}
