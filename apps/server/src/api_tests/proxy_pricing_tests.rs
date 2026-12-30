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

#[tokio::test]
async fn pricing_sync_routes_settings_validation_and_etag_304() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    use super::helpers::{auth_config, temp_test_dir};
    use crate::{
        api::{ManualClock, production_router_with_outbound_and_pricing_url},
        auth::CookieTransport,
        db::Database,
        keys::{ExternalKeyProvider, InMemoryKeyProvider},
        outbound::{OutboundClient, OutboundClientConfig, StaticDnsResolver},
    };

    let hits = Arc::new(AtomicUsize::new(0));
    let hits_clone = hits.clone();
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server_task = tokio::spawn(async move {
        loop {
            let Ok((sock, _)) = listener.accept().await else {
                break;
            };
            let hits_inner = hits_clone.clone();
            tokio::spawn(async move {
                let mut reader = BufReader::new(sock);
                let mut line = String::new();
                if reader.read_line(&mut line).await.unwrap_or(0) == 0 {
                    return;
                }
                let mut if_none_match = None;
                loop {
                    let mut h = String::new();
                    if reader.read_line(&mut h).await.unwrap_or(0) == 0 || h == "\r\n" {
                        break;
                    }
                    if let Some((k, v)) = h.split_once(':')
                        && k.trim().eq_ignore_ascii_case("if-none-match")
                    {
                        if_none_match = Some(v.trim().to_owned());
                    }
                }
                let count = hits_inner.fetch_add(1, Ordering::SeqCst);
                let mut sock = reader.into_inner();
                let resp = if if_none_match.as_deref() == Some("\"v1-etag\"") {
                    "HTTP/1.1 304 Not Modified\r\nETag: \"v1-etag\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                } else if count == 0 {
                    let body = json!({
                        "acme": {
                            "models": {
                                "acme-pro-1": { "cost": { "input": 1.5, "output": 4.5, "cache_read": 0.15 }, "limit": { "context": 200000 } }
                            }
                        }
                    })
                    .to_string();
                    format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nETag: \"v1-etag\"\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    )
                } else {
                    "HTTP/1.1 503 Service Unavailable\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
                };
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });

    let root = temp_test_dir("pricing-sync-api");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [0x79u8; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let resolver = Arc::new(StaticDnsResolver::new(vec![(
        "models.example.test".to_owned(),
        vec![localhost_entry("models.example.test").1],
    )]));
    let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
        resolver,
        OutboundClientConfig::default(),
        vec![port],
    ));
    let clock = Arc::new(ManualClock::new(1_765_400_000));
    let router = production_router_with_outbound_and_pricing_url(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys),
        outbound,
        clock.clone(),
        format!("http://models.example.test:{port}/api.json"),
    )
    .layer(axum::extract::connect_info::MockConnectInfo(
        "127.0.0.1:4320".parse::<std::net::SocketAddr>().unwrap(),
    ));

    // 1. Unauthenticated GET/POST rejected with 401.
    assert_eq!(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/pricing/sync")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;

    // Missing CSRF/Origin on POST /api/pricing/sync is rejected.
    assert_eq!(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/pricing/sync")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap()
            .status(),
        StatusCode::UNAUTHORIZED
    );

    // 2. Settings validation rejects invalid interval & accepts valid sync settings.
    assert_eq!(
        router
            .clone()
            .oneshot(authed_request(
                Method::PATCH,
                "/api/settings",
                &cookie,
                &csrf,
                r#"{"pricingSyncIntervalHours":999}"#,
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        router
            .clone()
            .oneshot(authed_request(
                Method::PATCH,
                "/api/settings",
                &cookie,
                &csrf,
                r#"{"pricingSyncEnabled":true,"pricingSyncIntervalHours":12}"#,
            ))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    // 3. First POST /api/pricing/sync fetches 200 OK and stores slim catalog.
    let first_sync = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/pricing/sync",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(first_sync.status(), StatusCode::OK);
    let first_json = response_json(first_sync).await;
    assert_eq!(first_json["enabled"], true);
    assert_eq!(first_json["intervalHours"], 12);
    assert_eq!(first_json["modelCount"], 2);
    assert!(first_json["lastError"].is_null());
    let first_ts = first_json["lastSyncedAt"].as_str().unwrap().to_owned();
    let window = db.model_context_window("reseller/ACME-pro-1").await;
    assert_eq!(window.unwrap(), Some(200_000));

    // 4. Second POST /api/pricing/sync sends If-None-Match -> 304 Not Modified, updates timestamp.
    clock.set(1_765_400_005);
    let second_sync = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/pricing/sync",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    assert_eq!(second_sync.status(), StatusCode::OK);
    let second_json = response_json(second_sync).await;
    assert_eq!(second_json["modelCount"], 2);
    assert!(second_json["lastError"].is_null());
    assert_ne!(second_json["lastSyncedAt"].as_str().unwrap(), first_ts);

    // 5. GET /api/pricing/sync reflects persisted status.
    let status_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/pricing/sync")
                .header(COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(status_res.status(), StatusCode::OK);
    let status_json = response_json(status_res).await;
    assert_eq!(status_json["modelCount"], 2);
    assert_eq!(status_json["running"], false);

    // 6. A catalog stored before context windows existed is fetched again in full:
    // without If-None-Match the fixture answers 503 instead of 304.
    sqlx::query("DELETE FROM kv WHERE key = 'context_windows'")
        .execute(&db.pool)
        .await
        .unwrap();
    let refetch = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/pricing/sync",
            &cookie,
            &csrf,
            "",
        ))
        .await
        .unwrap();
    let refetch_json = response_json(refetch).await;
    assert_eq!(refetch_json["lastError"], "upstream returned HTTP 503");

    server_task.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
