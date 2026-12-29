use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::connect_info::MockConnectInfo,
    http::{HeaderMap, Method, Request, StatusCode},
    routing::get,
};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::{
    api::{ManualClock, production_router_from_state},
    auth::CookieTransport,
    outbound::{OutboundClient, OutboundClientConfig, StaticDnsResolver},
    shared::http::{CSRF_HEADER, production_state_with_outbound},
};

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, csrf_for, login, production_request,
};

const URI: &str = "/api/system/update/check";
const UPSTREAM_HOST: &str = "releases.example.test";
/// Text in every upstream error body; it must never reach the dashboard.
const UPSTREAM_SECRET: &str = "upstream-detail-7f3a";

/// A local stand-in for the GitHub "latest release" route.
#[derive(Clone)]
struct Upstream {
    answer: Arc<Mutex<(StatusCode, String)>>,
    seen: Arc<Mutex<Vec<HeaderMap>>>,
}

impl Upstream {
    fn answer(&self, status: StatusCode, body: impl Into<String>) {
        *self.answer.lock().unwrap() = (status, body.into());
    }

    fn release(&self, tag: &str) {
        let body = json!({ "tag_name": tag, "html_url": "https://evil.example/release" });
        self.answer(StatusCode::OK, body.to_string());
    }

    fn hits(&self) -> usize {
        self.seen.lock().unwrap().len()
    }
}

async fn setup() -> (Router, Upstream, Arc<ManualClock>) {
    let upstream = Upstream {
        answer: Arc::new(Mutex::new((StatusCode::NOT_FOUND, String::new()))),
        seen: Arc::default(),
    };
    let handler = upstream.clone();
    let app = Router::new().route(
        "/latest",
        get(move |headers: HeaderMap| async move {
            handler.seen.lock().unwrap().push(headers);
            handler.answer.lock().unwrap().clone()
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move { axum::serve(listener, app).await });

    let resolver = Arc::new(StaticDnsResolver::new(vec![(
        UPSTREAM_HOST.to_owned(),
        vec!["127.0.0.1".parse().unwrap()],
    )]));
    let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
        resolver,
        OutboundClientConfig::default(),
        vec![port],
    ));
    let clock = Arc::new(ManualClock::new(10_000));
    let state = production_state_with_outbound(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        None,
        None,
        outbound,
        clock.clone(),
    )
    .with_release_url_for_test(format!("http://{UPSTREAM_HOST}:{port}/latest"));
    let router = production_router_from_state(state).layer(MockConnectInfo(
        "127.0.0.1:3010".parse::<std::net::SocketAddr>().unwrap(),
    ));
    (router, upstream, clock)
}

async fn session(router: &Router) -> (String, String) {
    let response = login(router, PASSWORD).await;
    assert_eq!(response.status(), StatusCode::OK);
    let cookie = cookie_from(&response);
    let csrf = csrf_for(router, &cookie).await;
    (cookie, csrf)
}

async fn send(router: &Router, request: Request<Body>) -> (StatusCode, Value) {
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), 4096).await.unwrap();
    (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
}

async fn check(router: &Router) -> (StatusCode, Value) {
    let (cookie, csrf) = session(router).await;
    send(
        router,
        authed_request(Method::POST, URI, &cookie, &csrf, ""),
    )
    .await
}

#[tokio::test]
async fn check_needs_a_session_csrf_and_origin() {
    let (router, upstream, _clock) = setup().await;
    upstream.release("v1.3.0");
    let (status, _) = send(&router, production_request(Method::POST, URI, "")).await;
    assert_eq!(status, StatusCode::UNAUTHORIZED);

    let (cookie, csrf) = session(&router).await;
    let mut no_csrf = authed_request(Method::POST, URI, &cookie, &csrf, "");
    no_csrf.headers_mut().remove(CSRF_HEADER);
    let mut foreign_origin = authed_request(Method::POST, URI, &cookie, &csrf, "");
    foreign_origin
        .headers_mut()
        .insert("origin", "http://evil.example".parse().unwrap());
    for request in [no_csrf, foreign_origin] {
        assert_eq!(send(&router, request).await.0, StatusCode::UNAUTHORIZED);
    }
    assert_eq!(upstream.hits(), 0);
}

#[tokio::test]
async fn check_reports_the_latest_release_and_sends_no_identity() {
    let (router, upstream, _clock) = setup().await;
    upstream.release("v1.3.0");

    let (status, body) = check(&router).await;

    assert_eq!(status, StatusCode::OK);
    // Tests are a local build; the notes link comes from the tag, not the response.
    assert_eq!(
        body,
        json!({
            "current": null,
            "latest": "1.3.0",
            "updateAvailable": false,
            "notesUrl": "https://github.com/gilanggsb/routrix/releases/tag/v1.3.0"
        })
    );
    let seen = upstream.seen.lock().unwrap();
    assert_eq!(seen[0]["user-agent"], "routrix-update-check");
    for header in ["authorization", "cookie", "referer", "origin"] {
        assert!(!seen[0].contains_key(header), "{header}");
    }
}

#[tokio::test]
async fn a_successful_answer_is_cached_for_ten_minutes() {
    let (router, upstream, clock) = setup().await;
    upstream.release("v1.3.0");
    assert_eq!(check(&router).await.1["latest"], "1.3.0");

    upstream.release("v1.4.0");
    clock.set(10_000 + 599);
    assert_eq!(check(&router).await.1["latest"], "1.3.0");
    assert_eq!(upstream.hits(), 1);

    clock.set(10_000 + 600);
    assert_eq!(check(&router).await.1["latest"], "1.4.0");
    assert_eq!(upstream.hits(), 2);
}

#[tokio::test]
async fn upstream_failures_are_clear_errors_and_are_not_cached() {
    let (router, upstream, _clock) = setup().await;
    let oversized = json!({ "tag_name": "v1.3.0", "body": "x".repeat(2 * 1024 * 1024) });
    let bad_tag = |tag: &str| (StatusCode::OK, json!({ "tag_name": tag }).to_string());
    let failure = |status| (status, UPSTREAM_SECRET.to_owned());
    let cases = [
        (failure(StatusCode::INTERNAL_SERVER_ERROR), 502, "HTTP 500"),
        (failure(StatusCode::NOT_FOUND), 502, "HTTP 404"),
        (failure(StatusCode::FORBIDDEN), 503, "rate limit"),
        (failure(StatusCode::TOO_MANY_REQUESTS), 503, "rate limit"),
        (failure(StatusCode::OK), 502, "unexpected"),
        (bad_tag("1.3.0"), 502, "unexpected"),
        (bad_tag("v1.3.0-rc1"), 502, "unexpected"),
        (bad_tag("v1.3.0/../../evil"), 502, "unexpected"),
        ((StatusCode::OK, oversized.to_string()), 502, "reach GitHub"),
    ];
    for ((status, body), expected, text) in cases {
        upstream.answer(status, body);
        let (got, body) = check(&router).await;
        assert_eq!(got.as_u16(), expected, "{text}: {body}");
        let error = body["error"].as_str().unwrap_or_default();
        assert!(error.contains(text), "{error}");
        assert!(!error.contains(UPSTREAM_SECRET));
    }

    // The app keeps working and the next good answer is used.
    upstream.release("v1.3.0");
    assert_eq!(check(&router).await.0, StatusCode::OK);
}
