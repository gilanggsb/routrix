use axum::{
    body::{Body, to_bytes},
    http::{
        Request, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE, RETRY_AFTER},
    },
};
use serde_json::json;
use tower::ServiceExt;

use super::{
    gateway_fallback_tests::seed_fallback_fixture,
    helpers::{localhost_entry, setup_outbound_db_router, spawn_http_script_server},
};

fn request(model: &str) -> Request<Body> {
    Request::builder()
        .uri("/v1/chat/completions")
        .method("POST")
        .header(AUTHORIZATION, "Bearer sk-live-wire")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"model":model,"messages":[{"role":"user","content":"hi"}]}).to_string(),
        ))
        .unwrap()
}

#[tokio::test]
async fn fallback_consumes_one_admission_and_local_rejection_never_dispatches() {
    let (p1, hits1, h1) = spawn_http_script_server(vec![
        "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into(),
    ])
    .await;
    let body = json!({"id":"msg","type":"message","role":"assistant","model":"claude-sonnet","content":[{"type":"text","text":"ok"}],"stop_reason":"end_turn","usage":{"input_tokens":1,"output_tokens":1}}).to_string();
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let (p2, hits2, h2) = spawn_http_script_server(vec![response]).await;
    let (root, db, keys, router) = setup_outbound_db_router(
        "t3-admission",
        91,
        1_765_325_000,
        "127.0.0.1:4311",
        vec![localhost_entry("rl.example"), localhost_entry("cl.example")],
        vec![p1, p2],
    )
    .await;
    seed_fallback_fixture(&db, keys.as_ref(), p1, p2).await;
    db.update_api_key_metadata(
        "k-pub",
        None,
        None,
        None,
        None,
        [None, None, None, Some(Some(1)), None],
    )
    .await
    .unwrap();
    let first = router.clone().oneshot(request("smart")).await.unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let _ = to_bytes(first.into_body(), 65536).await.unwrap();
    assert_eq!(hits1.lock().unwrap().len(), 1);
    assert_eq!(hits2.lock().unwrap().len(), 1);
    let second = router.oneshot(request("openai/gpt-primary")).await.unwrap();
    assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(second.headers().contains_key(RETRY_AFTER));
    let value: serde_json::Value =
        serde_json::from_slice(&to_bytes(second.into_body(), 4096).await.unwrap()).unwrap();
    assert_eq!(value["code"], "rpm_limit");
    assert_eq!(hits1.lock().unwrap().len(), 1);
    assert_eq!(hits2.lock().unwrap().len(), 1);
    h1.abort();
    h2.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(root);
}
