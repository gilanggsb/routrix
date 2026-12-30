//! A text-only model gets a placeholder where the image was; a vision model, or one
//! the table does not know, gets the image. A fallback attempt decides on its own.

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{
        Method, Request, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE},
    },
};
use serde_json::{Value, json};
use tower::ServiceExt;

use crate::db::{ApiKeyInput, ComboInput, ProviderConnectionInput};

use super::helpers::{localhost_entry, setup_outbound_db_router, spawn_http_script_server};

const PLACEHOLDER: &str = "[image omitted: model has no vision support]";
const IMAGE_DATA: &str = "VISIONb64TESTq7Zx93KdPw";

fn ok_answer() -> String {
    let body = json!({
        "id": "up_1", "object": "chat.completion", "model": "m",
        "choices": [{ "index": 0, "finish_reason": "stop",
            "message": { "role": "assistant", "content": "ok" } }],
        "usage": { "prompt_tokens": 5, "completion_tokens": 1 }
    })
    .to_string();
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn server_error() -> String {
    "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        .to_owned()
}

fn image_request(model: &str) -> Value {
    json!({ "model": model, "messages": [{ "role": "user", "content": [
        { "type": "text", "text": "what is this" },
        { "type": "image_url", "image_url": {
            "url": format!("data:image/png;base64,{IMAGE_DATA}") } },
        { "type": "text", "text": "answer briefly" }
    ] }] })
}

/// The `content` of the first message in the JSON body of a captured request.
fn message_content(raw: &str) -> Value {
    let (_, body) = raw.split_once("\r\n\r\n").expect("request has a body");
    let json: Value = serde_json::from_str(body).expect("request body is JSON");
    json["messages"][0]["content"].clone()
}

struct Setup {
    root: std::path::PathBuf,
    db: Arc<crate::db::Database>,
    router: Router,
    captured: Arc<Mutex<Vec<String>>>,
    server: tokio::task::JoinHandle<()>,
}

async fn setup(responses: Vec<String>) -> Setup {
    let (port, captured, server) = spawn_http_script_server(responses).await;
    let (root, db, keys, router) = setup_outbound_db_router(
        "gateway-vision",
        117,
        1_765_325_000,
        "127.0.0.1:4318",
        vec![localhost_entry("vis.example")],
        vec![port],
    )
    .await;
    db.upsert_api_key(
        keys.as_ref(),
        &ApiKeyInput {
            id: "key-vis".to_owned(),
            plaintext_key: "sk-vis".to_owned(),
            name: "Vis".to_owned(),
            machine_id: None,
            is_active: true,
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            access_restricted: false,
            access_allow: None,
        },
    )
    .await
    .unwrap();
    db.upsert_provider_connection(
        keys.as_ref(),
        &ProviderConnectionInput {
            id: "conn-vis".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Vis".to_owned(),
            email: None,
            priority: 10,
            is_active: true,
            data: json!({ "baseUrl": format!("http://vis.example:{port}/v1"), "apiKey": "up-key" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    db.upsert_combo(&ComboInput {
        id: "combo-vis".to_owned(),
        name: "vis-combo".to_owned(),
        kind: "fallback".to_owned(),
        models: json!(["openai/deepseek-chat", "openai/gpt-4o"]),
        created_at: "2026-12-10T00:00:00Z".to_owned(),
        updated_at: "2026-12-10T00:00:00Z".to_owned(),
    })
    .await
    .unwrap();
    Setup {
        root,
        db,
        router,
        captured,
        server,
    }
}

async fn send(router: &Router, body: &Value) -> StatusCode {
    let response = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/v1/chat/completions")
                .header(AUTHORIZATION, "Bearer sk-vis")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let _ = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
    status
}

async fn finish(setup: Setup) {
    setup.server.abort();
    setup.db.close().await;
    let _ = std::fs::remove_dir_all(setup.root);
}

#[tokio::test]
async fn text_only_model_gets_placeholder() {
    let setup = setup(vec![ok_answer()]).await;
    let status = send(&setup.router, &image_request("openai/deepseek-chat")).await;
    assert_eq!(status, StatusCode::OK);

    let raw = setup.captured.lock().unwrap()[0].clone();
    assert!(!raw.contains(IMAGE_DATA), "image reached a text-only model");
    // With no image left the parts render as one string, in the original order.
    assert_eq!(
        message_content(&raw),
        format!("what is this{PLACEHOLDER}answer briefly")
    );
    finish(setup).await;
}

#[tokio::test]
async fn vision_model_keeps_image() {
    let setup = setup(vec![ok_answer()]).await;
    let status = send(&setup.router, &image_request("openai/gpt-4o")).await;
    assert_eq!(status, StatusCode::OK);

    let raw = setup.captured.lock().unwrap()[0].clone();
    assert!(raw.contains(IMAGE_DATA));
    assert!(!raw.contains(PLACEHOLDER));
    assert_eq!(message_content(&raw)[1]["type"], "image_url");
    finish(setup).await;
}

#[tokio::test]
async fn unknown_model_keeps_image() {
    let setup = setup(vec![ok_answer()]).await;
    let status = send(&setup.router, &image_request("openai/some-future-model")).await;
    assert_eq!(status, StatusCode::OK);

    let raw = setup.captured.lock().unwrap()[0].clone();
    assert!(raw.contains(IMAGE_DATA));
    assert!(!raw.contains(PLACEHOLDER));
    finish(setup).await;
}

#[tokio::test]
async fn fallback_to_text_only_candidate_strips_only_that_attempt() {
    // The combo tries the text-only model first and it fails. The next candidate,
    // a vision model, must still get the original image.
    let setup = setup(vec![server_error(), ok_answer()]).await;
    let status = send(&setup.router, &image_request("vis-combo")).await;
    assert_eq!(status, StatusCode::OK);

    let captured = setup.captured.lock().unwrap().clone();
    assert_eq!(captured.len(), 2);
    assert!(!captured[0].contains(IMAGE_DATA), "text-only attempt");
    assert!(captured[0].contains(PLACEHOLDER));
    assert!(
        captured[1].contains(IMAGE_DATA),
        "vision attempt lost image"
    );
    assert!(!captured[1].contains(PLACEHOLDER));
    finish(setup).await;
}
