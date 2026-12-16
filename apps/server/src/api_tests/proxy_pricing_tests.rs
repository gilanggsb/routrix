use axum::{
    body::Body,
    http::{Method, Request, StatusCode, header::COOKIE},
};
use serde_json::json;
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::TcpListener,
};
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, authed_request, cookie_from, csrf_for, localhost_entry, login, response_json,
    setup_outbound_db_router,
};

#[tokio::test]
async fn proxy_pool_probe_gateway_proxy_tunnel_and_pricing_metering_work_end_to_end() {
    let upstream_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let upstream_port = upstream_listener.local_addr().unwrap().port();
    let h_up = tokio::spawn(async move {
        loop {
            let Ok((mut sock, _)) = upstream_listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let _ = sock.read(&mut buf).await;
                let body = json!({
                    "id": "chatcmpl-p11",
                    "object": "chat.completion",
                    "model": "gpt-4o-mini",
                    "choices": [{
                        "index": 0,
                        "message": { "role": "assistant", "content": "via proxy ok" },
                        "finish_reason": "stop"
                    }],
                    "usage": { "prompt_tokens": 1000, "completion_tokens": 500, "total_tokens": 1500 }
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

    let proxy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy_port = proxy_listener.local_addr().unwrap().port();
    let h_proxy = tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = proxy_listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut reader = BufReader::new(sock);
                let mut req_line = String::new();
                if reader.read_line(&mut req_line).await.unwrap_or(0) == 0 {
                    return;
                }
                let mut saw_auth = None;
                loop {
                    let mut line = String::new();
                    if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = line.split_once(':')
                        && k.trim().eq_ignore_ascii_case("proxy-authorization")
                    {
                        saw_auth = Some(v.trim().to_owned());
                    }
                }
                let mut client_sock = reader.into_inner();
                if saw_auth.as_deref() != Some("Basic cG9vbC11OnBvb2wtc3VwZXItc2VjcmV0") {
                    let _ = client_sock
                        .write_all(b"HTTP/1.1 407 Proxy Auth Required\r\n\r\n")
                        .await;
                    return;
                }
                if req_line.starts_with("CONNECT ") {
                    let _ = client_sock
                        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                        .await;
                    if let Ok(mut up_sock) =
                        tokio::net::TcpStream::connect(("127.0.0.1", upstream_port)).await
                    {
                        let _ = tokio::io::copy_bidirectional(&mut client_sock, &mut up_sock).await;
                    }
                }
            });
        }
    });

    let (root, db, _keys, router) = setup_outbound_db_router(
        "p11-proxy-pricing",
        0x78u8,
        1_765_360_000,
        "127.0.0.1:4319",
        vec![
            localhost_entry("upstream.example.test"),
            localhost_entry("proxy.example.test"),
        ],
        vec![upstream_port, proxy_port],
    )
    .await;

    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;

    // 1. Seed proxy pool & test via POST /api/proxy-pools/{id}/test.
    let create_pool_body = format!(
        r#"{{"id":"pool-live","isActive":true,"data":{{"proxyUrl":"http://proxy.example.test:{proxy_port}","username":"pool-u","password":"pool-super-secret"}}}}"#
    );
    assert_eq!(
        router
            .clone()
            .oneshot(authed_request(
                Method::POST,
                "/api/proxy-pools",
                &cookie,
                &csrf,
                &create_pool_body,
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );

    let test_pool_body =
        format!(r#"{{"targetUrl":"http://upstream.example.test:{upstream_port}"}}"#);
    let test_pool_res = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/proxy-pools/pool-live/test",
            &cookie,
            &csrf,
            &test_pool_body,
        ))
        .await
        .unwrap();
    assert_eq!(test_pool_res.status(), StatusCode::OK);
    let test_pool_json = response_json(test_pool_res).await;
    assert_eq!(test_pool_json["valid"], true);
    assert_eq!(test_pool_json["testStatus"], "ok");
    assert_eq!(
        test_pool_json["proxyPool"]["data"]["password"],
        "[REDACTED]"
    );

    // 2. Pricing GET / PATCH / DELETE.
    let patch_res = router
        .clone()
        .oneshot(authed_request(
            Method::PATCH,
            "/api/pricing",
            &cookie,
            &csrf,
            r#"{"rates":{"openai/gpt-4o-mini":{"input":2.0,"output":4.0}}}"#,
        ))
        .await
        .unwrap();
    assert_eq!(patch_res.status(), StatusCode::OK);
    assert_eq!(
        response_json(patch_res).await["overrides"]["openai/gpt-4o-mini"]["input"],
        2.0
    );

    // 3. Execute dashboard chat through the active proxy pool and verify metered cost > 0.
    let create_conn_body = format!(
        r#"{{"id":"conn-proxy","provider":"openai","authType":"apikey","name":"Proxied","priority":1,"isActive":true,"data":{{"baseUrl":"http://upstream.example.test:{upstream_port}/v1","apiKey":"sk-up"}}}}"#
    );
    assert_eq!(
        router
            .clone()
            .oneshot(authed_request(
                Method::POST,
                "/api/providers",
                &cookie,
                &csrf,
                &create_conn_body,
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );

    let chat_res = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/dashboard/chat/completions",
            &cookie,
            &csrf,
            r#"{"model":"openai/gpt-4o-mini","messages":[{"role":"user","content":"hi"}],"stream":false}"#,
        ))
        .await
        .unwrap();
    assert_eq!(chat_res.status(), StatusCode::OK);
    assert_eq!(
        response_json(chat_res).await["choices"][0]["message"]["content"],
        "via proxy ok"
    );

    assert_eq!(
        router
            .clone()
            .oneshot(authed_request(
                Method::POST,
                "/api/keys",
                &cookie,
                &csrf,
                r#"{"id":"key-claude-only","name":"Claude Only","plaintextKey":"sk-claude-only-padded-for-min-length-32-chars","isActive":true,"accessRestricted":true,"accessAllow":"[\"claude/*\"]"}"#,
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::CREATED
    );
    let restricted_chat = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/dashboard/chat/completions",
            &cookie,
            &csrf,
            r#"{"apiKeyId":"key-claude-only","model":"openai/gpt-4o-mini","messages":[{"role":"user","content":"hi"}],"stream":false}"#,
        ))
        .await
        .unwrap();
    assert_eq!(restricted_chat.status(), StatusCode::FORBIDDEN);

    let usage_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/usage/stats")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(usage_res.status(), StatusCode::OK);
    let total_cost = response_json(usage_res).await["totalCost"]
        .as_f64()
        .unwrap();
    // (1000 * 2.0 + 500 * 4.0) / 1_000_000 = 0.004
    assert!((total_cost - 0.004).abs() < 1e-9);

    assert_eq!(
        router
            .clone()
            .oneshot(authed_request(
                Method::DELETE,
                "/api/pricing?model=openai%2Fgpt-4o-mini",
                &cookie,
                &csrf,
                "",
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    h_proxy.abort();
    h_up.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
