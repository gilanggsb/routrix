//! Custom connection headers reach all upstream paths with references resolved,
//! and a resolved value never goes to a log or to an origin without the password.

use std::sync::{Arc, Mutex};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{
        HeaderValue, Method, Request, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE},
    },
};
use serde_json::{Value, json};
use sqlx::Row;
use tokio::task::JoinHandle;
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, authed_request, cookie_from, csrf_for, localhost_entry, login,
    setup_outbound_db_router, spawn_http_script_server,
};
use crate::{
    db::{ApiKeyInput, Database},
    shared::{console_log::console_log, http::REAUTH_PASSWORD_HEADER},
};

const PUBLIC: [u8; 4] = [93, 184, 216, 34];
const SECRET: &str = "hdr-fixture-secret-91ab";

struct Upstream {
    port: u16,
    captured: Arc<Mutex<Vec<String>>>,
    task: JoinHandle<()>,
}

impl Upstream {
    async fn new(responses: Vec<String>) -> Self {
        let (port, captured, task) = spawn_http_script_server(responses).await;
        Self {
            port,
            captured,
            task,
        }
    }

    fn base_url(&self) -> String {
        format!("http://up.example:{}/v1", self.port)
    }

    /// The captured requests, lowercased.
    fn requests(&self) -> Vec<String> {
        self.captured
            .lock()
            .unwrap()
            .iter()
            .map(|raw| raw.to_ascii_lowercase())
            .collect()
    }
}

fn answer(status: &str, extra: &str, body: &str) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: application/json\r\n{extra}Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn chat_ok() -> String {
    let body = json!({
        "id": "up_1", "object": "chat.completion", "model": "m",
        "choices": [{ "index": 0, "finish_reason": "stop",
            "message": { "role": "assistant", "content": "ok" } }],
        "usage": { "prompt_tokens": 1, "completion_tokens": 1 }
    });
    answer("200 OK", "", &body.to_string())
}

struct Fixture {
    root: std::path::PathBuf,
    db: Arc<Database>,
    router: Router,
    cookie: String,
    csrf: String,
}

impl Fixture {
    async fn new(name: &str, upstreams: &[&Upstream]) -> Self {
        let (root, db, keys, router) = setup_outbound_db_router(
            name,
            0x73u8,
            1_765_340_000,
            "127.0.0.1:4322",
            vec![
                localhost_entry("up.example"),
                localhost_entry("other.example"),
                ("home.test", PUBLIC.into()),
                ("away.test", PUBLIC.into()),
            ],
            upstreams.iter().map(|upstream| upstream.port).collect(),
        )
        .await;
        db.upsert_api_key(
            keys.as_ref(),
            &ApiKeyInput {
                id: "key-hdr".to_owned(),
                plaintext_key: "sk-hdr".to_owned(),
                name: "Hdr".to_owned(),
                machine_id: None,
                is_active: true,
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                access_restricted: false,
                access_allow: None,
            },
        )
        .await
        .unwrap();
        let cookie = cookie_from(&login(&router, PASSWORD).await);
        let csrf = csrf_for(&router, &cookie).await;
        let fixture = Self {
            root,
            db,
            router,
            cookie,
            csrf,
        };
        let (status, _) = fixture
            .send(
                Method::POST,
                "/api/provider-env",
                json!({"name": "TOKEN_A", "value": SECRET}),
                true,
            )
            .await;
        assert_eq!(status, StatusCode::CREATED);
        fixture
    }

    async fn response(&self, request: Request<Body>) -> (StatusCode, Value) {
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 256 * 1024).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    async fn send(
        &self,
        method: Method,
        uri: &str,
        body: Value,
        reauth: bool,
    ) -> (StatusCode, Value) {
        let mut request = authed_request(method, uri, &self.cookie, &self.csrf, &body.to_string());
        if reauth {
            request
                .headers_mut()
                .insert(REAUTH_PASSWORD_HEADER, HeaderValue::from_static(PASSWORD));
        }
        self.response(request).await
    }

    async fn create(&self, data: Value) {
        let body = json!({"id": "c1", "provider": "openai", "name": "c1", "data": data});
        let (status, _) = self.send(Method::POST, "/api/providers", body, true).await;
        assert_eq!(status, StatusCode::CREATED);
    }

    async fn chat(&self) -> (StatusCode, Value) {
        let body = json!({"model": "openai/gpt-4o", "messages": [
            {"role": "user", "content": "hi"}
        ]});
        let request = Request::builder()
            .method(Method::POST)
            .uri("/v1/chat/completions")
            .header(AUTHORIZATION, "Bearer sk-hdr")
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_string()))
            .unwrap();
        self.response(request).await
    }

    async fn finish(self, upstreams: &[&Upstream]) {
        for upstream in upstreams {
            upstream.task.abort();
        }
        self.db.close().await;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn data(base_url: &str) -> Value {
    json!({
        "baseUrl": base_url,
        "apiKey": "up-key",
        "headers": [
            {"name": "X-Team", "value": "blue"},
            {"name": "x-team-token", "value": "Bearer {{TOKEN_A}}"}
        ]
    })
}

fn assert_has_headers(raw: &str) {
    assert!(raw.contains("x-team: blue\r\n"), "{raw}");
    assert!(
        raw.contains(&format!("x-team-token: bearer {SECRET}\r\n")),
        "{raw}"
    );
}

#[tokio::test]
async fn ref_resolves_on_gateway_request() {
    let upstream = Upstream::new(vec![chat_ok()]).await;
    let f = Fixture::new("hdr-gateway", &[&upstream]).await;
    f.create(data(&upstream.base_url())).await;

    let (status, _) = f.chat().await;
    assert_eq!(status, StatusCode::OK);
    let raw = upstream.requests().remove(0);
    assert_has_headers(&raw);
    assert!(raw.contains("authorization: bearer up-key"));
    f.finish(&[&upstream]).await;
}

#[tokio::test]
async fn ref_resolves_on_models_and_validate() {
    let ok = answer("200 OK", "", r#"{"data":[{"id":"m1"}]}"#);
    let upstream = Upstream::new(vec![ok.clone(), ok.clone(), ok]).await;
    let f = Fixture::new("hdr-models", &[&upstream]).await;
    f.create(data(&upstream.base_url())).await;

    let (status, _) = f
        .send(Method::GET, "/api/providers/c1/models", json!({}), false)
        .await;
    assert_eq!(status, StatusCode::OK);
    let validate = "/api/providers/validate";
    let (status, _) = f
        .send(Method::POST, validate, json!({"connectionId": "c1"}), false)
        .await;
    assert_eq!(status, StatusCode::OK);

    // A draft with a reference picks its own destination: password needed.
    let draft = json!({
        "baseUrl": upstream.base_url(),
        "headers": data("")["headers"]
    });
    let (status, body) = f.send(Method::POST, validate, draft.clone(), false).await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    assert_eq!(body, json!({"error": "reauth_required"}));
    assert_eq!(upstream.requests().len(), 2);
    let (status, _) = f.send(Method::POST, validate, draft, true).await;
    assert_eq!(status, StatusCode::OK);

    let requests = upstream.requests();
    assert_eq!(requests.len(), 3);
    requests.iter().for_each(|raw| assert_has_headers(raw));
    f.finish(&[&upstream]).await;
}

#[tokio::test]
async fn invalid_headers_are_rejected_on_write() {
    let f = Fixture::new("hdr-invalid", &[]).await;
    for headers in [
        json!([{"name": "x-secret", "value": "literal"}]),
        json!([{"name": "Authorization", "value": "{{TOKEN_A}}"}]),
        json!([{"name": "x-a", "value": "a\r\nb"}]),
    ] {
        let body = json!({"id": "c1", "provider": "openai", "name": "c1",
            "data": {"headers": headers}});
        let (status, _) = f.send(Method::POST, "/api/providers", body, true).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{headers}");
    }
    assert!(
        f.db.get_provider_connection_redacted("c1")
            .await
            .unwrap()
            .is_none()
    );
    f.finish(&[]).await;
}

#[tokio::test]
async fn missing_var_fails_request() {
    let upstream = Upstream::new(vec![chat_ok()]).await;
    let f = Fixture::new("hdr-missing", &[&upstream]).await;
    f.create(json!({
        "baseUrl": upstream.base_url(),
        "headers": [{"name": "x-a", "value": "{{NOPE}}"}]
    }))
    .await;

    let expected = json!({"error": "environment variable NOPE is not set"});
    let (status, body) = f.chat().await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(body, expected);
    let (status, body) = f
        .send(Method::GET, "/api/providers/c1/models", json!({}), false)
        .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(body, expected);
    let (status, body) = f
        .send(
            Method::POST,
            "/api/providers/validate",
            json!({"connectionId": "c1"}),
            false,
        )
        .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    assert_eq!(body, expected);
    assert!(upstream.requests().is_empty());
    f.finish(&[&upstream]).await;
}

#[tokio::test]
async fn moving_origin_with_ref_needs_reauth() {
    let f = Fixture::new("hdr-reauth", &[]).await;
    let home = "https://home.test/v1";
    let away = "https://away.test/v1";
    let headers = json!([{"name": "x-a", "value": "{{TOKEN_A}}"}]);
    let post = json!({"id": "c1", "provider": "openai", "name": "c1",
        "data": {"baseUrl": home, "headers": headers}});
    let (status, _) = f
        .send(Method::POST, "/api/providers", post.clone(), false)
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN, "new connection with a ref");
    let (status, _) = f.send(Method::POST, "/api/providers", post, true).await;
    assert_eq!(status, StatusCode::CREATED);

    let put = |base_url: &str, headers: &Value| {
        json!({"provider": "openai", "name": "c1",
            "data": {"baseUrl": base_url, "headers": headers}})
    };
    let uri = "/api/providers/c1";
    let (status, _) = f.send(Method::PUT, uri, put(home, &headers), false).await;
    assert_eq!(status, StatusCode::OK, "nothing moves");
    let (status, _) = f.send(Method::PUT, uri, put(away, &headers), false).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "origin moves");
    let more = json!([{"name": "x-a", "value": "{{TOKEN_A}} {{OTHER}}"}]);
    let (status, _) = f.send(Method::PUT, uri, put(home, &more), false).await;
    assert_eq!(status, StatusCode::FORBIDDEN, "reference added");
    let (status, _) = f.send(Method::PUT, uri, put(away, &headers), true).await;
    assert_eq!(status, StatusCode::OK);
    let (status, _) = f.send(Method::PUT, uri, put(home, &json!([])), false).await;
    assert_eq!(status, StatusCode::OK, "reference removed");
    f.finish(&[]).await;
}

#[tokio::test]
async fn moving_a_node_with_ref_needs_reauth() {
    let f = Fixture::new("hdr-node", &[]).await;
    let node = |base_url: &str| json!({"id": "n1", "type": "openai-compatible", "name": "n1", "baseUrl": base_url});
    let (status, _) = f
        .send(
            Method::POST,
            "/api/provider-nodes",
            node("https://home.test/v1"),
            false,
        )
        .await;
    assert_eq!(status, StatusCode::CREATED);
    let body = json!({"id": "c1", "provider": "n1", "name": "c1",
        "data": {"headers": [{"name": "x-a", "value": "{{TOKEN_A}}"}]}});
    let (status, _) = f.send(Method::POST, "/api/providers", body, true).await;
    assert_eq!(status, StatusCode::CREATED);

    let (status, _) = f
        .send(
            Method::PUT,
            "/api/provider-nodes/n1",
            node("https://away.test/v1"),
            false,
        )
        .await;
    assert_eq!(status, StatusCode::FORBIDDEN);
    f.finish(&[]).await;
}

#[tokio::test]
async fn resolved_value_redacted_in_log() {
    let echo = answer(
        "400 Bad Request",
        &format!("x-echo: {SECRET}\r\n"),
        &json!({"error": {"message": format!("bad header Bearer {SECRET}")}}).to_string(),
    );
    let upstream = Upstream::new(vec![echo]).await;
    let f = Fixture::new("hdr-redact", &[&upstream]).await;
    f.create(data(&upstream.base_url())).await;

    let (status, body) = f.chat().await;
    assert_eq!(status, StatusCode::BAD_REQUEST);
    assert!(!body.to_string().contains(SECRET));

    let stored: String = sqlx::query("SELECT data FROM requestDetails")
        .fetch_all(&f.db.pool)
        .await
        .unwrap()
        .iter()
        .map(|row| row.get::<String, _>("data"))
        .collect();
    assert!(stored.contains("bad header [REDACTED]"), "{stored}");
    assert!(!stored.contains(SECRET), "{stored}");
    let console = serde_json::to_string(&console_log().snapshot()).unwrap();
    assert!(!console.contains(SECRET));
    f.finish(&[&upstream]).await;
}

#[tokio::test]
async fn redirect_to_another_origin_drops_custom_headers() {
    let target = Upstream::new(vec![answer("200 OK", "", r#"{"data":[]}"#)]).await;
    let location = format!(
        "Location: http://other.example:{}/v1/models\r\n",
        target.port
    );
    let first = Upstream::new(vec![answer("307 Temporary Redirect", &location, "")]).await;
    let f = Fixture::new("hdr-redirect", &[&first, &target]).await;
    f.create(data(&first.base_url())).await;

    let (status, _) = f
        .send(Method::GET, "/api/providers/c1/models", json!({}), false)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_has_headers(&first.requests()[0]);
    let raw = target.requests().remove(0);
    assert!(!raw.contains("x-team"), "{raw}");
    assert!(!raw.contains(SECRET), "{raw}");
    f.finish(&[&first, &target]).await;
}
