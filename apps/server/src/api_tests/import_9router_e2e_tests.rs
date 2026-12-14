use axum::{
    body::Body,
    http::{
        Method, Request, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE, COOKIE},
    },
};
use serde_json::json;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
};
use tower::ServiceExt;

use crate::{api::REAUTH_PASSWORD_HEADER, security::REDACTED};

use super::helpers::{
    PASSWORD, authed_request, cookie_from, csrf_for, localhost_entry, login, response_json,
    setup_outbound_db_router,
};

#[tokio::test]
async fn database_import_9router_routes_prefix_combo_end_to_end() {
    let upstream_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_port = upstream_listener.local_addr().unwrap().port();
    let h_up = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = upstream_listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let read_len = sock.read(&mut buf).await.unwrap_or(0);
                let req_text = String::from_utf8_lossy(&buf[..read_len]);
                let has_expected_model = req_text.contains("\"wz/deepseek-v4.1-flash\"");
                let body = json!({
                    "id": "chatcmpl-9router-import",
                    "object": "chat.completion",
                    "model": "wz/deepseek-v4.1-flash",
                    "choices": [{
                        "index": 0,
                        "message": {
                            "role": "assistant",
                            "content": if has_expected_model { "prefix ok" } else { "wrong model" }
                        },
                        "finish_reason": "stop"
                    }],
                    "usage": { "prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15 }
                })
                .to_string();
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });

    let (root, db, _keys, router) = setup_outbound_db_router(
        "p12-9router-api",
        0x91u8,
        1_765_400_000,
        "127.0.0.1:4320",
        vec![localhost_entry("upstream.example.test")],
        vec![upstream_port],
    )
    .await;

    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;

    let import_body = json!({
        "settings": {
            "password": "$2b$10$legacybcryptpasswordplaceholder",
            "fallbackStrategy": "round-robin"
        },
        "providerConnections": [{
            "id": "conn-weize",
            "provider": "openai-compatible-chat-5963",
            "authType": "apikey",
            "name": "premkey",
            "priority": 1,
            "isActive": true,
            "apiKey": "weize-upstream-secret",
            "providerSpecificData": {
                "prefix": "weize",
                "baseUrl": format!("http://upstream.example.test:{upstream_port}/v1"),
                "connectionProxyEnabled": false,
                "connectionProxyUrl": ""
            }
        }],
        "providerNodes": [{
            "id": "openai-compatible-chat-5963",
            "type": "openai-compatible",
            "name": "Weize Router",
            "prefix": "weize",
            "baseUrl": format!("http://upstream.example.test:{upstream_port}/v1")
        }],
        "proxyPools": [],
        "apiKeys": [{
            "id": "key-1",
            "key": "sk-9router-client-1",
            "name": "MacHost",
            "isActive": true,
            "access": { "restricted": true, "allow": ["Fast", "weize/*"] }
        }],
        "combos": [{
            "id": "combo-fast",
            "name": "Fast",
            "kind": null,
            "models": ["weize/wz/deepseek-v4.1-flash"]
        }],
        "modelAliases": { "quick": "Fast" },
        "customModels": [{ "id": "wz/deepseek-v4.1-flash", "name": "wz/deepseek-v4.1-flash" }],
        "pricing": {}
    });

    let mut import_req = authed_request(
        Method::POST,
        "/api/settings/database",
        &cookie,
        &csrf,
        &import_body.to_string(),
    );
    import_req
        .headers_mut()
        .insert(REAUTH_PASSWORD_HEADER, PASSWORD.parse().unwrap());
    assert_eq!(
        router.clone().oneshot(import_req).await.unwrap().status(),
        StatusCode::OK
    );

    let providers_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/providers")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(providers_res.status(), StatusCode::OK);
    assert_eq!(
        response_json(providers_res).await["connections"][0]["data"]["apiKey"],
        REDACTED
    );

    let chat_req = Request::builder()
        .method(Method::POST)
        .uri("/v1/chat/completions")
        .header(AUTHORIZATION, "Bearer sk-9router-client-1")
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(
            r#"{"model":"Fast","messages":[{"role":"user","content":"hi"}]}"#,
        ))
        .unwrap();
    let chat_res = router.clone().oneshot(chat_req).await.unwrap();
    assert_eq!(chat_res.status(), StatusCode::OK);
    assert_eq!(
        response_json(chat_res).await["choices"][0]["message"]["content"],
        "prefix ok"
    );

    let history_res = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/usage/history?page=1&pageSize=10",
            &cookie,
            "",
            "",
        ))
        .await
        .unwrap();
    assert_eq!(history_res.status(), StatusCode::OK);
    let history_json = response_json(history_res).await;
    assert_eq!(
        history_json["history"][0]["model"],
        "wz/deepseek-v4.1-flash"
    );
    assert_eq!(history_json["history"][0]["requestedModel"], "Fast");

    let breakdown_res = router
        .clone()
        .oneshot(authed_request(
            Method::GET,
            "/api/usage/breakdown?period=all",
            &cookie,
            "",
            "",
        ))
        .await
        .unwrap();
    assert_eq!(breakdown_res.status(), StatusCode::OK);
    let breakdown_json = response_json(breakdown_res).await;
    assert_eq!(
        breakdown_json["models"]["items"][0]["label"],
        "wz/deepseek-v4.1-flash"
    );
    assert_eq!(
        breakdown_json["modelDetails"][0]["model"],
        "wz/deepseek-v4.1-flash"
    );
    assert_eq!(breakdown_json["modelDetails"][0]["requestedModel"], "Fast");

    h_up.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
