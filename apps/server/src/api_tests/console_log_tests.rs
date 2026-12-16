use axum::{
    http::{
        Method, StatusCode,
        header::{CACHE_CONTROL, CONTENT_TYPE},
    },
    response::Response,
};
use http_body_util::BodyExt;
use serde_json::Value;
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, authed_request, cookie_from, csrf_for, login, production_request, response_json,
    setup_outbound_db_router,
};
use crate::shared::console_log::console_log;

async fn read_frame(response: &mut Response) -> String {
    let mut collected = String::new();
    while let Some(frame) = response.body_mut().frame().await {
        if let Ok(data) = frame.unwrap().into_data() {
            collected.push_str(&String::from_utf8_lossy(&data));
            if let Some(end) = collected.find("\n\n") {
                return collected[..end].to_owned();
            }
        }
    }
    collected
}

// The console log is process-wide, so all assertions live in one test to avoid races.
#[tokio::test]
async fn console_log_endpoints_require_auth_stream_and_clear() {
    let (_root, _db, _keys, router) = setup_outbound_db_router(
        "console-log",
        26,
        1_735_689_600,
        "127.0.0.1:1234",
        vec![],
        vec![],
    )
    .await;

    for (method, uri) in [
        (Method::GET, "/api/console-logs"),
        (Method::GET, "/api/console-logs/stream"),
        (Method::DELETE, "/api/console-logs"),
    ] {
        let res = router
            .clone()
            .oneshot(production_request(method, uri, ""))
            .await
            .unwrap();
        assert_eq!(res.status(), StatusCode::UNAUTHORIZED, "{uri}");
    }

    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;

    // Other tests write to the shared buffer too, so every check uses unique markers.
    console_log().info("test", "console-log-test first line");

    // Snapshot endpoint.
    let res = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/console-logs",
            &cookie,
            "",
            "",
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    let body = response_json(res).await;
    let first = body["entries"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["message"] == "console-log-test first line")
        .expect("marker line in snapshot");
    assert_eq!(first["level"], "info");

    // Stream: snapshot first, then a newly pushed line.
    let mut stream = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/console-logs/stream",
            &cookie,
            "",
            "",
        ))
        .await
        .unwrap();
    assert_eq!(stream.status(), StatusCode::OK);
    assert_eq!(
        stream.headers().get(CONTENT_TYPE).unwrap(),
        "text/event-stream; charset=utf-8"
    );
    assert_eq!(stream.headers().get(CACHE_CONTROL).unwrap(), "no-cache");

    let first = read_frame(&mut stream).await;
    let snapshot: Value = serde_json::from_str(first.strip_prefix("data: ").unwrap()).unwrap();
    assert!(
        snapshot["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["message"] == "console-log-test first line")
    );

    console_log().warn("test", "console-log-test live line");
    let entry = loop {
        let frame = read_frame(&mut stream).await;
        let entry: Value = serde_json::from_str(frame.strip_prefix("data: ").unwrap()).unwrap();
        if entry["message"] == "console-log-test live line" {
            break entry;
        }
    };
    assert_eq!(entry["level"], "warn");

    // DELETE without CSRF is rejected and keeps the buffer.
    let res = router
        .clone()
        .oneshot(authed_request(
            Method::DELETE,
            "/api/console-logs",
            &cookie,
            "",
            "",
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
    assert!(
        console_log()
            .snapshot()
            .iter()
            .any(|e| e.message == "console-log-test live line")
    );

    // DELETE with valid CSRF empties the buffer.
    let res = router
        .clone()
        .oneshot(authed_request(
            Method::DELETE,
            "/api/console-logs",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);
    assert!(
        !console_log()
            .snapshot()
            .iter()
            .any(|e| e.message.starts_with("console-log-test"))
    );
}
