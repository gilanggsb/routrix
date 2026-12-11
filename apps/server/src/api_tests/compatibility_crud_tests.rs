use axum::{
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode},
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use super::{
    compatibility_crud_checks::{verify_proxy_pools_and_crud, verify_v1_compat_endpoints},
    helpers::{
        PASSWORD, authed_request, cookie_from, csrf_for, localhost_entry, login,
        production_request, setup_outbound_db_router,
    },
};

#[tokio::test]
async fn compatibility_core_endpoints_enforce_t010_count_tokens_web_fetch_ssrf_and_crud_auth() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                let req_text = String::from_utf8_lossy(&buf[..n]);
                let (ctype, body) = if req_text.starts_with("GET ") {
                    ("text/plain", "fetched-public-doc".to_owned())
                } else {
                    (
                        "application/json",
                        json!({
                            "id": "resp-compact-1",
                            "object": "response",
                            "status": "completed",
                            "model": "gpt-4o",
                            "output": [{ "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": "compacted" }] }],
                            "usage": { "input_tokens": 4, "output_tokens": 2 }
                        })
                        .to_string(),
                    )
                };
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });

    let (root, db, _keys, router) = setup_outbound_db_router(
        "api-p5-compat",
        71u8,
        1_765_330_000,
        "127.0.0.1:4311",
        vec![localhost_entry("public.example.test")],
        vec![port],
    )
    .await;

    let health = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(health.status(), StatusCode::NO_CONTENT);

    let req_login = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/settings/require-login")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(req_login.status(), StatusCode::OK);
    let req_login_json: Value =
        serde_json::from_slice(&to_bytes(req_login.into_body(), 1024).await.unwrap()).unwrap();
    assert_eq!(req_login_json["requireLogin"], true);

    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;

    let unauth_models = router
        .clone()
        .oneshot(production_request(
            Method::PUT,
            "/api/models",
            r#"{"alias":"fast","model":"openai/gpt-4o-mini"}"#,
        ))
        .await
        .unwrap();
    assert_eq!(unauth_models.status(), StatusCode::UNAUTHORIZED);

    let put_alias = authed_request(
        Method::PUT,
        "/api/models",
        &cookie,
        &csrf,
        r#"{"alias":"fast","model":"openai/gpt-4o-mini"}"#,
    );
    assert_eq!(
        router.clone().oneshot(put_alias).await.unwrap().status(),
        StatusCode::OK
    );
    assert_eq!(
        db.get_alias("fast").await.unwrap().as_deref(),
        Some("openai/gpt-4o-mini")
    );
    assert_eq!(db.get_alias("openai/gpt-4o-mini").await.unwrap(), None);

    let create_key = authed_request(
        Method::POST,
        "/api/keys",
        &cookie,
        &csrf,
        r#"{"id":"k-p5","name":"Compat Key","plaintextKey":"sk-compat-key"}"#,
    );
    assert_eq!(
        router.clone().oneshot(create_key).await.unwrap().status(),
        StatusCode::CREATED
    );

    let keys_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/keys")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(keys_res.status(), StatusCode::OK);
    let keys_body = String::from_utf8(
        to_bytes(keys_res.into_body(), 16 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!keys_body.contains("sk-compat-key"));

    let create_provider_body = json!({
        "id": "prov-p5",
        "provider": "openai-responses",
        "authType": "apikey",
        "name": "Compat OpenAI",
        "priority": 1,
        "isActive": true,
        "data": {
            "apiKey": "sk-upstream-secret-p5",
            "baseUrl": format!("http://public.example.test:{port}/v1")
        }
    })
    .to_string();
    let cp_res = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/providers",
            &cookie,
            &csrf,
            &create_provider_body,
        ))
        .await
        .unwrap();
    assert_eq!(cp_res.status(), StatusCode::CREATED);
    let cp_text = String::from_utf8(
        to_bytes(cp_res.into_body(), 16 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!cp_text.contains("sk-upstream-secret-p5"));

    verify_v1_compat_endpoints(&router, port).await;
    verify_proxy_pools_and_crud(&router, &cookie, &csrf, port).await;

    handle.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
