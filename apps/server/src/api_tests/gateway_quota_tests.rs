use std::{
    fs,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use axum::{
    body::{Body, to_bytes},
    http::{
        Method, Request, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE, RETRY_AFTER},
    },
};
use serde_json::{Value, json};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpListener,
    sync::{Notify, mpsc},
};
use tower::ServiceExt;

use crate::{
    api::production_router_with_outbound,
    auth::CookieTransport,
    db::{ApiKeyInput, Database, ProviderConnectionInput},
    keys::ExternalKeyProvider,
    outbound::{OutboundClient, OutboundClientConfig, StaticDnsResolver},
};

use super::helpers::{
    auth_config, localhost_entry, response_json, setup_outbound_db_router_with_clock,
    spawn_http_script_server,
};

fn chat_request(token: &str, stream: bool) -> Request<Body> {
    Request::builder()
        .method(Method::POST)
        .uri("/v1/chat/completions")
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({
                "model": "openai/gpt-4o",
                "stream": stream,
                "messages": [{ "role": "user", "content": "hi" }]
            })
            .to_string(),
        ))
        .unwrap()
}

fn json_http_ok(prompt_tokens: i64, completion_tokens: i64) -> String {
    let body = json!({
        "id": "chatcmpl-q",
        "object": "chat.completion",
        "created": 1,
        "model": "gpt-4o",
        "choices": [{ "index": 0, "message": { "role": "assistant", "content": "ok" }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": prompt_tokens, "completion_tokens": completion_tokens, "total_tokens": prompt_tokens + completion_tokens }
    })
    .to_string();
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: upstream=quota-secret-cookie\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    )
}

fn sse_http_ok(prompt_tokens: i64, completion_tokens: i64) -> String {
    let chunk = json!({
        "id": "chatcmpl-s",
        "object": "chat.completion.chunk",
        "created": 1,
        "model": "gpt-4o",
        "choices": [{ "index": 0, "delta": { "content": "hi" }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": prompt_tokens, "completion_tokens": completion_tokens }
    });
    let sse = format!("data: {chunk}\n\ndata: [DONE]\n\n");
    format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        sse.len(),
        sse
    )
}

async fn seed_openai_conn_and_keys(db: &Database, keys: &dyn ExternalKeyProvider, port: u16) {
    db.upsert_provider_connection(
        keys,
        &ProviderConnectionInput {
            id: "conn-q".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Quota OA".to_owned(),
            email: None,
            priority: 10,
            is_active: true,
            data: json!({ "baseUrl": format!("http://quota.example:{port}/v1"), "apiKey": "oa-quota-secret" }),
            created_at: "2026-12-01T00:00:00Z".to_owned(),
            updated_at: "2026-12-01T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    for (id, raw) in [("k-quota", "sk-quota-1"), ("k-other", "sk-other-1")] {
        db.upsert_api_key(
            keys,
            &ApiKeyInput {
                id: id.to_owned(),
                plaintext_key: raw.to_owned(),
                name: id.to_owned(),
                machine_id: None,
                is_active: true,
                created_at: "2026-12-01T00:00:00Z".to_owned(),
                access_restricted: false,
                access_allow: None,
            },
        )
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn quota_enforces_daily_monthly_lifetime_rollovers_isolation_and_restart() {
    let (port, hits, server) = spawn_http_script_server(vec![
        json_http_ok(4, 2),
        sse_http_ok(3, 2),
        json_http_ok(1, 1),
        json_http_ok(4, 2),
        json_http_ok(4, 2),
    ])
    .await;
    // 2026-12-31T23:59:50Z
    let (root, db, keys, clock, router) = setup_outbound_db_router_with_clock(
        "quota-rollover",
        71,
        1_798_761_590,
        "127.0.0.1:4411",
        vec![localhost_entry("quota.example")],
        vec![port],
    )
    .await;
    seed_openai_conn_and_keys(&db, keys.as_ref(), port).await;
    db.update_api_key_metadata(
        "k-quota",
        None,
        None,
        None,
        None,
        [Some(Some(10)), Some(Some(15)), Some(Some(22)), None, None],
    )
    .await
    .unwrap();

    assert_eq!(
        router
            .clone()
            .oneshot(chat_request("sk-quota-1", false))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let sse_resp = router
        .clone()
        .oneshot(chat_request("sk-quota-1", true))
        .await
        .unwrap();
    assert_eq!(sse_resp.status(), StatusCode::OK);
    let _ = to_bytes(sse_resp.into_body(), 65_536).await.unwrap();

    // Daily cap (11 >= 10) rejects before upstream dispatch with UTC midnight Retry-After.
    let before_hits = hits.lock().unwrap().len();
    let denied = router
        .clone()
        .oneshot(chat_request("sk-quota-1", false))
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(denied.headers().get(RETRY_AFTER).unwrap(), "10");
    assert_eq!(response_json(denied).await["code"], "daily_token_limit");
    assert_eq!(hits.lock().unwrap().len(), before_hits);

    // Other key remains isolated and unlimited.
    assert_eq!(
        router
            .clone()
            .oneshot(chat_request("sk-other-1", false))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    // Roll over UTC day & month -> 2027-01-01T00:00:05Z (lifetime is 11 < 22).
    clock.set(1_798_761_605);
    assert_eq!(
        router
            .clone()
            .oneshot(chat_request("sk-quota-1", false))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );

    // Policy update preserves existing consumption (17), and reaching lifetime cap emits no Retry-After.
    db.update_api_key_metadata(
        "k-quota",
        None,
        None,
        None,
        None,
        [Some(Some(100)), Some(Some(100)), Some(Some(20)), None, None],
    )
    .await
    .unwrap();
    assert_eq!(
        router
            .clone()
            .oneshot(chat_request("sk-quota-1", false))
            .await
            .unwrap()
            .status(),
        StatusCode::OK
    );
    let lifetime_denied = router
        .clone()
        .oneshot(chat_request("sk-quota-1", false))
        .await
        .unwrap();
    assert_eq!(lifetime_denied.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(lifetime_denied.headers().get(RETRY_AFTER).is_none());
    assert_eq!(
        response_json(lifetime_denied).await["code"],
        "lifetime_token_limit"
    );

    // Next month rollover (2027-02-01) does NOT reset lifetime cap.
    clock.set(1_801_440_000);
    let still_denied = router
        .clone()
        .oneshot(chat_request("sk-quota-1", false))
        .await
        .unwrap();
    assert_eq!(still_denied.status(), StatusCode::TOO_MANY_REQUESTS);

    // Restart durability: close and reopen DB on same data dir.
    drop(router);
    db.close().await;
    let db2 = Arc::new(Database::open(&root).await.unwrap());
    db2.migrate(keys.as_ref()).await.unwrap();
    let outbound2 = Arc::new(OutboundClient::for_test_loopback_ports(
        Arc::new(StaticDnsResolver::new(
            [(
                "quota.example".to_owned(),
                vec!["127.0.0.1".parse().unwrap()],
            )]
            .into_iter()
            .collect(),
        )),
        OutboundClientConfig::default(),
        vec![port],
    ));
    let router2 = production_router_with_outbound(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db2.clone()),
        Some(keys.clone()),
        outbound2,
        clock,
    )
    .layer(axum::extract::connect_info::MockConnectInfo(
        "127.0.0.1:4412".parse::<std::net::SocketAddr>().unwrap(),
    ));
    let after_restart = router2
        .oneshot(chat_request("sk-quota-1", false))
        .await
        .unwrap();
    assert_eq!(after_restart.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(
        response_json(after_restart).await["code"],
        "lifetime_token_limit"
    );

    server.abort();
    db2.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn quota_attributes_midnight_spanning_request_to_admission_time() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let (entered_tx, mut entered_rx) = mpsc::channel::<()>(1);
    let release = Arc::new(Notify::new());
    let release_srv = release.clone();
    let srv = tokio::spawn(async move {
        let (mut sock, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 4096];
        let _ = sock.read(&mut buf).await;
        let _ = entered_tx.send(()).await;
        release_srv.notified().await;
        let _ = sock.write_all(json_http_ok(6, 4).as_bytes()).await;
        let _ = sock.shutdown().await;
    });

    // 2026-12-10T23:59:58Z
    let (root, db, keys, clock, router) = setup_outbound_db_router_with_clock(
        "quota-midnight",
        72,
        1_796_947_198,
        "127.0.0.1:4413",
        vec![localhost_entry("quota.example")],
        vec![port],
    )
    .await;
    seed_openai_conn_and_keys(&db, keys.as_ref(), port).await;
    db.update_api_key_metadata(
        "k-quota",
        None,
        None,
        None,
        None,
        [Some(Some(10)), None, None, None, None],
    )
    .await
    .unwrap();

    let req_task = tokio::spawn(router.clone().oneshot(chat_request("sk-quota-1", false)));
    tokio::time::timeout(Duration::from_secs(5), entered_rx.recv())
        .await
        .unwrap()
        .unwrap();
    // Advance across UTC midnight while upstream is in-flight -> 2026-12-11T00:00:05Z.
    clock.set(1_796_947_205);
    release.notify_waiters();
    assert_eq!(req_task.await.unwrap().unwrap().status(), StatusCode::OK);

    let dec10 = db
        .read_api_key_usage("k-quota", "2026-12-10")
        .await
        .unwrap();
    let dec11 = db
        .read_api_key_usage("k-quota", "2026-12-11")
        .await
        .unwrap();
    assert_eq!(dec10.daily_tokens, 10);
    assert_eq!(dec11.daily_tokens, 0);

    srv.abort();
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn quota_concurrent_soft_cap_overshoot_and_persistence_failure_surfacing() {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let arrived = Arc::new(AtomicUsize::new(0));
    let both_arrived = Arc::new(Notify::new());
    let arrived_srv = arrived.clone();
    let notify_srv = both_arrived.clone();
    let srv = tokio::spawn(async move {
        for _ in 0..4 {
            let Ok((mut sock, _)) = listener.accept().await else {
                break;
            };
            let arrived_req = arrived_srv.clone();
            let notify_req = notify_srv.clone();
            tokio::spawn(async move {
                let mut buf = [0u8; 4096];
                let _ = sock.read(&mut buf).await;
                let seq = arrived_req.fetch_add(1, Ordering::AcqRel);
                if seq == 1 {
                    notify_req.notify_waiters();
                } else if seq == 0 && arrived_req.load(Ordering::Acquire) < 2 {
                    notify_req.notified().await;
                }
                let resp = if seq == 3 {
                    sse_http_ok(2, 2)
                } else {
                    json_http_ok(5, 3)
                };
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            });
        }
    });

    let (root, db, keys, _clock, router) = setup_outbound_db_router_with_clock(
        "quota-overshoot-fail",
        73,
        1_796_900_000,
        "127.0.0.1:4414",
        vec![localhost_entry("quota.example")],
        vec![port],
    )
    .await;
    seed_openai_conn_and_keys(&db, keys.as_ref(), port).await;
    db.update_api_key_metadata(
        "k-quota",
        None,
        None,
        None,
        None,
        [Some(Some(10)), None, None, None, None],
    )
    .await
    .unwrap();

    // Two concurrent requests pass check before either commits -> 8 + 8 = 16 > 10 soft cap.
    let (r1, r2) = tokio::join!(
        router.clone().oneshot(chat_request("sk-quota-1", false)),
        router.clone().oneshot(chat_request("sk-quota-1", false))
    );
    assert_eq!(r1.unwrap().status(), StatusCode::OK);
    assert_eq!(r2.unwrap().status(), StatusCode::OK);
    assert_eq!(
        db.read_api_key_usage("k-quota", "2026-12-10")
            .await
            .unwrap()
            .daily_tokens,
        16
    );

    // Subsequent request is rejected locally.
    assert_eq!(
        router
            .clone()
            .oneshot(chat_request("sk-quota-1", false))
            .await
            .unwrap()
            .status(),
        StatusCode::TOO_MANY_REQUESTS
    );

    // Simulate accounting persistence failure on JSON and SSE for unlimited key without leaking secrets.
    sqlx::query(
        "CREATE TRIGGER fail_usage_write BEFORE INSERT ON apiKeyUsage BEGIN SELECT RAISE(ABORT, 'disk full'); END;",
    )
    .execute(&db.pool)
    .await
    .unwrap();
    let json_fail = router
        .clone()
        .oneshot(chat_request("sk-other-1", false))
        .await
        .unwrap();
    assert_eq!(json_fail.status(), StatusCode::SERVICE_UNAVAILABLE);
    let json_body: Value = response_json(json_fail).await;
    assert_eq!(json_body["code"], "usage_persistence_failed");
    assert!(!json_body.to_string().contains("oa-quota-secret"));
    assert!(!json_body.to_string().contains("quota-secret-cookie"));

    let sse_fail = router
        .clone()
        .oneshot(chat_request("sk-other-1", true))
        .await
        .unwrap();
    assert_eq!(sse_fail.status(), StatusCode::OK);
    let sse_text = String::from_utf8(
        to_bytes(sse_fail.into_body(), 65_536)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(sse_text.contains("usage_persistence_failed"), "{sse_text}");
    assert!(!sse_text.contains("oa-quota-secret"));

    // Simulate read failure during quota check -> explicit 503 quota_unavailable, never bypass.
    sqlx::query("DROP TABLE apiKeyUsage")
        .execute(&db.pool)
        .await
        .unwrap();
    let read_fail = router
        .oneshot(chat_request("sk-quota-1", false))
        .await
        .unwrap();
    assert_eq!(read_fail.status(), StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(response_json(read_fail).await["code"], "quota_unavailable");

    srv.abort();
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}
