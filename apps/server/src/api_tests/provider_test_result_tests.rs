//! The result of a connection or node test is stored and listed, and is dropped
//! when the tested settings change.

use axum::{
    Router,
    body::to_bytes,
    http::{Method, StatusCode},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, authed_request, cookie_from, csrf_for, localhost_entry, login,
    setup_outbound_db_router, spawn_http_script_server,
};

async fn send(
    router: &Router,
    cookie: &str,
    csrf: &str,
    method: Method,
    uri: &str,
    body: Value,
) -> (StatusCode, Value) {
    let request = authed_request(method, uri, cookie, csrf, &body.to_string());
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

#[tokio::test]
async fn connection_and_node_tests_are_stored() {
    let answer = |status: &str| {
        format!("HTTP/1.1 {status}\r\nContent-Length: 9\r\nConnection: close\r\n\r\nsk-echoed")
    };
    let (port, _, upstream) = spawn_http_script_server(vec![
        answer("200 OK"),
        answer("502 Bad Gateway"),
        answer("502 Bad Gateway"),
        answer("200 OK"),
        answer("200 OK"),
    ])
    .await;
    let base_url = format!("http://up.example:{port}/v1");
    let (root, db, _keys, router) = setup_outbound_db_router(
        "api-provider-test",
        0x75u8,
        1_765_340_000,
        "127.0.0.1:4324",
        vec![localhost_entry("up.example")],
        vec![port],
    )
    .await;
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;
    let call = async |method: Method, uri: &str, body: Value| {
        send(&router, &cookie, &csrf, method, uri, body).await
    };
    let get = async |uri: &str| call(Method::GET, uri, json!({})).await.1;

    let node = json!({"id": "n1", "type": "openai-compatible", "name": "n1",
        "data": {"baseUrl": base_url, "prefix": "np"}});
    let (status, _) = call(Method::POST, "/api/provider-nodes", node).await;
    assert_eq!(status, StatusCode::CREATED);
    let mut connection = json!({"id": "c1", "provider": "n1", "name": "c1",
        "data": {"apiKey": "up-key"}});
    let (status, _) = call(Method::POST, "/api/providers", connection.clone()).await;
    assert_eq!(status, StatusCode::CREATED);

    // A row that was never tested.
    let listed = get("/api/providers").await;
    assert_eq!(listed["connections"][0]["lastTest"], Value::Null);
    let nodes = get("/api/provider-nodes").await;
    assert_eq!(nodes["nodes"][0]["lastTest"], Value::Null);

    let test_connection = async || {
        let body = json!({"connectionId": "c1"});
        call(Method::POST, "/api/providers/validate", body).await
    };
    let (status, outcome) = test_connection().await;
    assert_eq!((status, &outcome["valid"]), (StatusCode::OK, &json!(true)));
    let stored = get("/api/providers/c1").await["connection"]["lastTest"].clone();
    assert_eq!(stored["ok"], true);
    assert_eq!(stored["status"], 200);
    assert!(stored["testedAt"].as_str().unwrap().ends_with('Z'));

    let (_, outcome) = call(
        Method::POST,
        "/api/provider-nodes/validate",
        json!({"nodeId": "n1"}),
    )
    .await;
    assert_eq!(outcome["status"], 502);
    let nodes = get("/api/provider-nodes").await;
    assert_eq!(nodes["nodes"][0]["lastTest"]["ok"], false);
    assert_eq!(nodes["nodes"][0]["lastTest"]["status"], 502);
    assert!(!nodes.to_string().contains("sk-echoed"));

    // A draft with another key is not the saved connection.
    let draft = json!({"connectionId": "c1", "apiKey": "other-key"});
    call(Method::POST, "/api/providers/validate", draft).await;
    let listed = get("/api/providers").await;
    assert_eq!(listed["connections"][0]["lastTest"]["status"], 200);

    // Pausing keeps the result, a new key drops it.
    connection["isActive"] = json!(false);
    connection["data"] = json!({"apiKey": "[REDACTED]"});
    let (status, _) = call(Method::PUT, "/api/providers/c1", connection.clone()).await;
    assert_eq!(status, StatusCode::OK);
    let listed = get("/api/providers").await;
    assert_eq!(listed["connections"][0]["lastTest"]["ok"], true);
    connection["data"] = json!({"apiKey": "new-key"});
    call(Method::PUT, "/api/providers/c1", connection).await;
    let listed = get("/api/providers").await;
    assert_eq!(listed["connections"][0]["lastTest"], Value::Null);

    // A failed save leaves the outcome of the test as it is.
    sqlx::query(
        "CREATE TRIGGER no_test BEFORE INSERT ON kv WHEN NEW.scope = 'provider_test'
         BEGIN SELECT RAISE(ABORT, 'no'); END",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    let (status, outcome) = test_connection().await;
    assert_eq!((status, &outcome["valid"]), (StatusCode::OK, &json!(true)));

    upstream.abort();
    let _ = std::fs::remove_dir_all(root);
}
