use std::sync::{Arc, Mutex};

use axum::{
    Router,
    http::{Method, StatusCode},
};
use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    task::JoinHandle,
};
use tower::ServiceExt;

use crate::db::{Database, ProviderConnectionInput};
use crate::keys::ExternalKeyProvider;

use super::helpers::{authed_request, response_json};

pub(super) async fn spawn_ssrf_probe_servers() -> (
    u16,
    JoinHandle<()>,
    u16,
    Arc<Mutex<Vec<String>>>,
    JoinHandle<()>,
) {
    let trap_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let trap_port = trap_listener.local_addr().unwrap().port();
    let trap_handle = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = trap_listener.accept().await else {
                break;
            };
            let mut buf = [0u8; 2048];
            let _ = sock.read(&mut buf).await;
            let _ = sock
                .write_all(b"HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/latest/meta-data/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .await;
            let _ = sock.shutdown().await;
        }
    });

    let ok_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let ok_port = ok_listener.local_addr().unwrap().port();
    let captured_auth = Arc::new(Mutex::new(Vec::<String>::new()));
    let captured_auth_clone = Arc::clone(&captured_auth);
    let ok_handle = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = ok_listener.accept().await else {
                break;
            };
            let mut buf = [0u8; 2048];
            let n = sock.read(&mut buf).await.unwrap_or(0);
            let raw_req = String::from_utf8_lossy(&buf[..n]).to_string();
            captured_auth_clone.lock().unwrap().push(raw_req.clone());
            let first_line = raw_req.lines().next().unwrap_or("");
            let response = if first_line.starts_with("GET /v1 ") {
                b"HTTP/1.1 404 Not Found\r\nContent-Length: 9\r\nConnection: close\r\n\r\nnot found"
                    .as_slice()
            } else if first_line.starts_with("GET /forbidden-v1 ") {
                b"HTTP/1.1 403 Forbidden\r\nContent-Length: 9\r\nConnection: close\r\n\r\nforbidden"
                    .as_slice()
            } else if first_line.starts_with("GET /loop-v1 ") {
                b"HTTP/1.1 301 Moved Permanently\r\nLocation: /loop-v1/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .as_slice()
            } else if first_line.starts_with("GET /loop-v1/ ") {
                b"HTTP/1.1 308 Permanent Redirect\r\nLocation: /loop-v1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    .as_slice()
            } else {
                b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".as_slice()
            };
            let _ = sock.write_all(response).await;
            let _ = sock.shutdown().await;
        }
    });

    (trap_port, trap_handle, ok_port, captured_auth, ok_handle)
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn verify_wire_validation_and_redirect_traps(
    router: &Router,
    db: &Database,
    keys: &dyn ExternalKeyProvider,
    cookie: &str,
    csrf: &str,
    ok_port: u16,
    trap_port: u16,
    captured_auth: &Arc<Mutex<Vec<String>>>,
) {
    let val_by_id = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/provider-nodes/validate",
            cookie,
            csrf,
            r#"{"nodeId":"wire-node"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(val_by_id.status(), StatusCode::OK);
    let val_by_id_json = response_json(val_by_id).await;
    assert_eq!(val_by_id_json["valid"], true);
    assert_eq!(val_by_id_json["status"], 200);

    db.upsert_provider_connection(
        keys,
        &ProviderConnectionInput {
            id: "conn-ok".to_owned(),
            provider: "openai-compatible".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Conn OK".to_owned(),
            email: None,
            priority: 1,
            is_active: true,
            data: json!({
                "baseUrl": format!("http://wire-ok.example:{ok_port}/v1/chat"),
                "apiKey": "provider-secret-key"
            }),
            created_at: "2026-12-09T00:00:00Z".to_owned(),
            updated_at: "2026-12-09T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();

    let val_conn = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/providers/validate",
            cookie,
            csrf,
            r#"{"connectionId":"conn-ok"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(val_conn.status(), StatusCode::OK);
    assert!(captured_auth.lock().unwrap().iter().any(|raw| {
        raw.to_ascii_lowercase()
            .contains("authorization: bearer provider-secret-key")
    }));

    db.upsert_provider_connection(
        keys,
        &ProviderConnectionInput {
            id: "conn-v1-fallback".to_owned(),
            provider: "openai-compatible".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Conn Fallback".to_owned(),
            email: None,
            priority: 2,
            is_active: true,
            data: json!({
                "baseUrl": format!("http://wire-ok.example:{ok_port}/v1"),
                "apiKey": "fallback-secret-key"
            }),
            created_at: "2026-12-09T00:00:00Z".to_owned(),
            updated_at: "2026-12-09T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();

    let val_fallback = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/providers/validate",
            cookie,
            csrf,
            r#"{"connectionId":"conn-v1-fallback"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(val_fallback.status(), StatusCode::OK);
    let val_fallback_json = response_json(val_fallback).await;
    assert_eq!(val_fallback_json["valid"], true);
    assert_eq!(val_fallback_json["status"], 200);
    assert_eq!(val_fallback_json["fallback"], "models");
    assert_eq!(val_fallback_json["baseStatus"], 404);
    assert!(captured_auth.lock().unwrap().iter().any(|raw| {
        let lower = raw.to_ascii_lowercase();
        lower.starts_with("get /v1/models ")
            && lower.contains("authorization: bearer fallback-secret-key")
    }));

    // A bare base URL that answers 403 (e.g. nginx forbids `/v1/`) still falls back to `/models`.
    let forbidden_payload = json!({
        "baseUrl": format!("http://wire-ok.example:{ok_port}/forbidden-v1")
    })
    .to_string();
    let val_forbidden = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/providers/validate",
            cookie,
            csrf,
            &forbidden_payload,
        ))
        .await
        .unwrap();
    assert_eq!(val_forbidden.status(), StatusCode::OK);
    let val_forbidden_json = response_json(val_forbidden).await;
    assert_eq!(val_forbidden_json["valid"], true);
    assert_eq!(val_forbidden_json["status"], 200);
    assert_eq!(val_forbidden_json["fallback"], "models");
    assert_eq!(val_forbidden_json["baseStatus"], 403);

    // Regression: nginx 301 (/v1 -> /v1/) ping-ponging with app 308 (/v1/ -> /v1)
    // must fall back to /models instead of looping into max_redirects -> 400.
    let loop_payload = json!({
        "baseUrl": format!("http://wire-ok.example:{ok_port}/loop-v1"),
        "apiKey": "provider-secret-key"
    })
    .to_string();
    let val_loop = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/providers/validate",
            cookie,
            csrf,
            &loop_payload,
        ))
        .await
        .unwrap();
    assert_eq!(val_loop.status(), StatusCode::OK);
    let val_loop_json = response_json(val_loop).await;
    assert_eq!(val_loop_json["valid"], true);
    assert_eq!(val_loop_json["status"], 200);
    assert_eq!(val_loop_json["fallback"], "models");
    assert_eq!(val_loop_json["baseStatus"], 301);

    let trap_payload = json!({
        "baseUrl": format!("http://wire-trap.example:{trap_port}/check")
    })
    .to_string();
    let trap_res = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/providers/validate",
            cookie,
            csrf,
            &trap_payload,
        ))
        .await
        .unwrap();
    assert_eq!(trap_res.status(), StatusCode::BAD_REQUEST);

    db.insert_raw_provider_node_for_test(
        "legacy-evil-node",
        "openai-compatible",
        "Legacy Evil",
        &json!({ "baseUrl": "http://169.254.169.254/latest/meta-data/" }),
    )
    .await
    .unwrap();
    for endpoint in ["/api/provider-nodes/validate", "/api/providers/validate"] {
        let legacy_res = router
            .clone()
            .oneshot(authed_request(
                Method::POST,
                endpoint,
                cookie,
                csrf,
                r#"{"nodeId":"legacy-evil-node"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(
            legacy_res.status(),
            StatusCode::BAD_REQUEST,
            "legacy node unexpectedly allowed at {endpoint}"
        );
    }

    for conflicting in [
        r#"{"nodeId":"wire-node","baseUrl":"https://public.example/v1"}"#,
        r#"{"baseUrl":"https://public.example/v1","url":"http://127.0.0.1/admin"}"#,
    ] {
        let conflict = router
            .clone()
            .oneshot(authed_request(
                Method::POST,
                "/api/providers/validate",
                cookie,
                csrf,
                conflicting,
            ))
            .await
            .unwrap();
        assert_eq!(conflict.status(), StatusCode::BAD_REQUEST);
    }
}
