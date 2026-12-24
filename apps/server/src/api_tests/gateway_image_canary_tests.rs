//! A base64 image travels to the provider and nowhere else: not to logs, usage rows,
//! request details, the monitoring snapshot or the console log.

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{
        Method, Request, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE, COOKIE},
    },
};
use serde_json::{Value, json};
use sqlx::Row;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use crate::{
    auth::CookieTransport,
    db::{ApiKeyInput, Database, ProviderConnectionInput},
    keys::InMemoryKeyProvider,
    outbound::{OutboundClient, StaticDnsResolver},
    shared::{
        console_log::console_log,
        http::{
            ManualClock, MonitoringTracker, monitoring::estimate_context_breakdown,
            production_state_with_outbound,
        },
    },
};

use super::helpers::{
    PASSWORD, auth_config, cookie_from, localhost_entry, login, response_json, temp_test_dir,
};

/// Valid base64 characters only, and found nowhere else in the request.
const CANARY: &str = "CANARYb64LEAKTESTq7Zx93KdPw";
/// Rides in an unknown content part, which the gateway drops with a warning.
const DROPPED_CANARY: &str = "DROPPEDb64LEAKTESTm4Rt81Vy";
/// Rides in a malformed data URI, which the gateway rejects with a 400.
const REJECTED_CANARY: &str = "REJECTEDb64LEAKTESTn2Hc65Ws";
const PROMPT: &str = "what is this";

fn data_uri() -> String {
    format!("data:image/png;base64,iVBORw0KGgo{CANARY}AAAA==")
}

/// The same question and image in each client format.
fn request_for(path: &str) -> Value {
    match path {
        "/v1/messages" => json!({ "model": "openai/m", "max_tokens": 16, "messages": [{
            "role": "user", "content": [
                { "type": "text", "text": PROMPT },
                { "type": "image", "source": {
                    "type": "base64", "media_type": "image/png",
                    "data": format!("iVBORw0KGgo{CANARY}AAAA==")
                } }
            ]
        }] }),
        "/v1/responses" => json!({ "model": "openai/m", "input": [{
            "role": "user", "content": [
                { "type": "input_text", "text": PROMPT },
                { "type": "input_image", "image_url": data_uri() }
            ]
        }] }),
        _ => chat_request(false, vec![]),
    }
}

fn chat_request(stream: bool, extra_parts: Vec<Value>) -> Value {
    let mut content = vec![
        json!({ "type": "text", "text": PROMPT }),
        json!({ "type": "image_url", "image_url": { "url": data_uri() } }),
    ];
    content.extend(extra_parts);
    json!({ "model": "openai/m", "stream": stream, "messages": [{
        "role": "user", "content": content
    }] })
}

/// The request with its image parts cut out, whatever the client format.
fn without_images(mut body: Value) -> Value {
    for key in ["messages", "input"] {
        let Some(items) = body.get_mut(key).and_then(Value::as_array_mut) else {
            continue;
        };
        for item in items {
            if let Some(parts) = item.get_mut("content").and_then(Value::as_array_mut) {
                parts.retain(|part| {
                    !matches!(
                        part["type"].as_str(),
                        Some("image" | "image_url" | "input_image")
                    )
                });
            }
        }
    }
    body
}

fn http_ok(content_type: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn chat_json_answer() -> String {
    let body = json!({
        "id": "up_1", "object": "chat.completion", "model": "m",
        "choices": [{ "index": 0, "finish_reason": "stop",
            "message": { "role": "assistant", "content": "a cat" } }],
        "usage": { "prompt_tokens": 11, "completion_tokens": 2 }
    });
    http_ok("application/json", &body.to_string())
}

fn chat_sse_answer() -> String {
    let chunk = |delta: Value, finish: Value| {
        json!({ "id": "up_1", "model": "m",
            "choices": [{ "index": 0, "delta": delta, "finish_reason": finish }] })
    };
    let usage = json!({ "id": "up_1", "model": "m", "choices": [],
        "usage": { "prompt_tokens": 11, "completion_tokens": 2 } });
    let frames = [
        chunk(
            json!({ "role": "assistant", "content": "a cat" }),
            Value::Null,
        ),
        chunk(json!({}), json!("stop")),
        usage,
    ];
    let body: String = frames
        .iter()
        .map(|frame| format!("data: {frame}\n\n"))
        .collect::<String>()
        + "data: [DONE]\n\n";
    http_ok("text/event-stream", &body)
}

/// Like `spawn_http_script_server`, but reads the whole request: an image body is
/// larger than the single read that helper does.
async fn spawn_full_capture_server(
    responses: Vec<String>,
) -> (u16, Arc<Mutex<Vec<String>>>, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let captured = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&captured);
    let handle = tokio::spawn(async move {
        for response in responses {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let mut raw = Vec::new();
            let mut chunk = [0u8; 8192];
            while !request_complete(&raw) {
                match socket.read(&mut chunk).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => raw.extend_from_slice(&chunk[..n]),
                }
            }
            sink.lock()
                .unwrap()
                .push(String::from_utf8_lossy(&raw).into_owned());
            let _ = socket.write_all(response.as_bytes()).await;
            let _ = socket.shutdown().await;
        }
    });
    (port, captured, handle)
}

fn request_complete(raw: &[u8]) -> bool {
    let text = String::from_utf8_lossy(raw);
    let Some((head, body)) = text.split_once("\r\n\r\n") else {
        return false;
    };
    let head = head.to_ascii_lowercase();
    match head
        .lines()
        .find_map(|line| line.strip_prefix("content-length:"))
    {
        Some(len) => body.len() >= len.trim().parse::<usize>().unwrap_or(0),
        None => body.ends_with("0\r\n\r\n"),
    }
}

struct Fixture {
    root: std::path::PathBuf,
    db: Arc<Database>,
    monitoring: Arc<MonitoringTracker>,
    router: Router,
}

async fn fixture(port: u16) -> Fixture {
    let root = temp_test_dir("gateway-image-canary");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys = Arc::new(InMemoryKeyProvider::single(1, [113; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    db.upsert_api_key(
        keys.as_ref(),
        &ApiKeyInput {
            id: "key-img".to_owned(),
            plaintext_key: "sk-img".to_owned(),
            name: "Img".to_owned(),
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
            id: "conn-img".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Img".to_owned(),
            email: None,
            priority: 10,
            is_active: true,
            data: json!({ "baseUrl": format!("http://img.example:{port}/v1"), "apiKey": "up-key" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    let resolver = Arc::new(StaticDnsResolver::new(
        [localhost_entry("img.example")]
            .into_iter()
            .map(|(host, ip)| (host.to_owned(), vec![ip]))
            .collect(),
    ));
    let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
        resolver,
        Default::default(),
        vec![port],
    ));
    let state = production_state_with_outbound(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys),
        outbound,
        Arc::new(ManualClock::new(1_765_325_000)),
    );
    let monitoring = state.monitoring.clone();
    let router = super::super::production_router_from_state(state).layer(
        axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:4317".parse::<std::net::SocketAddr>().unwrap(),
        ),
    );
    Fixture {
        root,
        db,
        monitoring,
        router,
    }
}

async fn send(router: &Router, path: &str, body: &Value) -> (StatusCode, String) {
    let request = Request::builder()
        .method(Method::POST)
        .uri(path)
        .header(AUTHORIZATION, "Bearer sk-img")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .unwrap();
    let response = router.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
    (status, String::from_utf8_lossy(&bytes).into_owned())
}

/// Every text column the gateway writes about a request.
async fn stored_text(db: &Database) -> String {
    let mut text = String::new();
    for sql in [
        "SELECT COALESCE(meta, '') FROM usageHistory",
        "SELECT data FROM usageDaily",
        "SELECT data FROM requestDetails",
        "SELECT value FROM kv",
    ] {
        let rows = sqlx::query(sql).fetch_all(&db.pool).await.unwrap();
        for row in rows {
            text.push_str(&row.get::<String, _>(0));
        }
    }
    text
}

fn assert_no_canary(place: &str, text: &str) {
    for canary in [CANARY, DROPPED_CANARY, REJECTED_CANARY] {
        assert!(!text.contains(canary), "{canary} leaked into {place}");
    }
}

#[tokio::test]
async fn image_base64_canary_never_logged() {
    let answers = vec![
        chat_json_answer(),
        chat_json_answer(),
        chat_json_answer(),
        chat_sse_answer(),
        chat_json_answer(),
    ];
    let (port, upstream_requests, _server) = spawn_full_capture_server(answers).await;
    let Fixture {
        root,
        db,
        monitoring,
        router,
    } = fixture(port).await;

    let mut answers = Vec::new();
    for path in ["/v1/chat/completions", "/v1/messages", "/v1/responses"] {
        let (status, body) = send(&router, path, &request_for(path)).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        answers.push(body);
    }
    let (status, body) = send(&router, "/v1/chat/completions", &chat_request(true, vec![])).await;
    assert_eq!(status, StatusCode::OK, "{body}");
    answers.push(body);
    // An unknown part is dropped with a warning that must not carry its data.
    let unknown = json!({ "type": "mystery_blob", "data": DROPPED_CANARY });
    let (status, body) = send(
        &router,
        "/v1/chat/completions",
        &chat_request(false, vec![unknown]),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{body}");
    answers.push(body);
    // A malformed data URI is a 400 whose message must not echo it.
    let malformed = json!({ "model": "openai/m", "messages": [{ "role": "user", "content": [
        { "type": "image_url", "image_url": { "url": format!("data:image/png,{REJECTED_CANARY}") } }
    ] }] });
    let (status, body) = send(&router, "/v1/chat/completions", &malformed).await;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    answers.push(body);

    // The provider got the image bytes, in all five requests that reached it.
    let received = upstream_requests.lock().unwrap().clone();
    assert_eq!(received.len(), 5);
    for (index, request) in received.iter().enumerate() {
        assert!(
            request.contains(CANARY),
            "upstream request {index} lost the image"
        );
    }
    assert!(!received.iter().any(|r| r.contains(REJECTED_CANARY)));

    // Client answers.
    assert_no_canary("a client response", &answers.join("\n"));

    // Console log (the app's tracing output, also sent to stderr).
    let console = serde_json::to_string(&console_log().snapshot()).unwrap();
    assert!(
        console.contains("unsupported content part"),
        "warn not logged"
    );
    assert_no_canary("the console log", &console);

    // Usage rows and request details, stored and as the API serves them.
    let stored = stored_text(&db).await;
    assert!(
        stored.contains("up_1") || stored.contains("200"),
        "no detail stored"
    );
    assert_no_canary("stored usage rows and details", &stored);
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    for uri in [
        "/api/usage",
        "/api/usage/history",
        "/api/usage/request-details",
    ] {
        let response = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK, "{uri}");
        assert_no_canary(uri, &response_json(response).await.to_string());
    }

    // Monitoring snapshot with loop signal and context breakdown. Image bytes are not
    // text, so the breakdown counts the prompt only.
    let snapshot = serde_json::to_value(monitoring.snapshot()).unwrap();
    assert_no_canary("the monitoring snapshot", &snapshot.to_string());
    let recent = snapshot["recentRequests"].as_array().unwrap();
    assert!(recent.len() >= 5, "{recent:?}");
    let paths = ["/v1/chat/completions", "/v1/messages", "/v1/responses"];
    for (entry, path) in recent.iter().zip(paths) {
        let text_only = estimate_context_breakdown(&without_images(request_for(path)));
        assert_eq!(
            entry["contextBreakdown"]["total"], text_only.total,
            "{path}"
        );
    }

    db.close().await;
    let _ = std::fs::remove_dir_all(root);
}
