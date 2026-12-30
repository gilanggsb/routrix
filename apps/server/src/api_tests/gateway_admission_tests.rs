use axum::{
    body::{Body, to_bytes},
    http::{
        Method, Request, StatusCode,
        header::{AUTHORIZATION, CONTENT_TYPE, RETRY_AFTER},
    },
};
use serde_json::json;
use tower::ServiceExt;

use crate::{
    features::keys::limiter::{
        AdmissionError, BackendUnavailable, BoxFuture, Lease, Limiter, Permit, Policy,
    },
    outbound::OutboundClientConfig,
};

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicUsize, Ordering},
};

struct PendingReleaseLimiter {
    active: Arc<AtomicUsize>,
    entered: Mutex<Option<tokio::sync::oneshot::Sender<()>>>,
    release: Arc<tokio::sync::Notify>,
    releases: Arc<AtomicUsize>,
}

struct PendingReleaseLease {
    active: Arc<AtomicUsize>,
    release: Arc<tokio::sync::Notify>,
    releases: Arc<AtomicUsize>,
    pending: Option<tokio::sync::oneshot::Sender<()>>,
    released: bool,
}

impl Limiter for PendingReleaseLimiter {
    fn admit<'a>(
        &'a self,
        _key: &'a str,
        policy: Policy,
        _now: std::time::Duration,
    ) -> BoxFuture<'a, Result<Permit, AdmissionError>> {
        Box::pin(async move {
            if policy
                .concurrent
                .is_some_and(|limit| self.active.load(Ordering::Acquire) as u64 >= limit)
            {
                return Err(AdmissionError::Concurrent);
            }
            self.active.fetch_add(1, Ordering::AcqRel);
            Ok(Permit::new(Box::new(PendingReleaseLease {
                active: self.active.clone(),
                release: self.release.clone(),
                releases: self.releases.clone(),
                pending: self.entered.lock().unwrap().take(),
                released: false,
            })))
        })
    }
}

impl Lease for PendingReleaseLease {
    fn release(&mut self) -> BoxFuture<'_, Result<(), BackendUnavailable>> {
        Box::pin(async move {
            if let Some(entered) = self.pending.take() {
                let _ = entered.send(());
            }
            if !self.released {
                self.release.notified().await;
                self.active.fetch_sub(1, Ordering::AcqRel);
                self.releases.fetch_add(1, Ordering::AcqRel);
                self.released = true;
            }
            Ok(())
        })
    }
}

impl Drop for PendingReleaseLease {
    fn drop(&mut self) {
        if !self.released {
            self.active.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

use super::{
    gateway_fallback_tests::seed_fallback_fixture,
    helpers::{
        PASSWORD, authed_request, cookie_from, csrf_for, localhost_entry, login,
        setup_outbound_db_router, setup_outbound_db_router_with_barrier,
        setup_outbound_db_router_with_config, spawn_http_script_server, test_router_with_limiter,
    },
};

fn request(model: &str) -> Request<Body> {
    request_with_token(model, "sk-live-wire")
}

fn request_with_token(model: &str, token: &str) -> Request<Body> {
    Request::builder()
        .uri("/v1/chat/completions")
        .method("POST")
        .header(AUTHORIZATION, format!("Bearer {token}"))
        .header(CONTENT_TYPE, "application/json")
        .body(Body::from(
            json!({"model":model,"messages":[{"role":"user","content":"hi"}]}).to_string(),
        ))
        .unwrap()
}

#[tokio::test]
async fn keyed_dashboard_and_v1_requests_share_concurrent_admission() {
    use std::{sync::Arc, time::Duration};
    use tokio::{sync::oneshot, time::timeout};

    let body = json!({
        "id": "chatcmpl-keyed",
        "object": "chat.completion",
        "model": "gpt-primary",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
    })
    .to_string();
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let (upstream_port, hits, upstream) =
        spawn_http_script_server(vec![response.clone(), response]).await;
    let (entered_tx, entered_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    let barrier = Arc::new(std::sync::Mutex::new(Some((entered_tx, release_rx))));
    let (root, db, keys, router) = setup_outbound_db_router_with_barrier(
        "t3-keyed-admission",
        94,
        1_765_325_000,
        "127.0.0.1:4314",
        vec![localhost_entry("upstream.example")],
        vec![upstream_port],
        Some(barrier),
    )
    .await;
    db.upsert_api_key(
        keys.as_ref(),
        &crate::db::ApiKeyInput {
            id: "key-dashboard".to_owned(),
            plaintext_key: "sk-dashboard".to_owned(),
            name: "Dashboard Key".to_owned(),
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
        &crate::db::ProviderConnectionInput {
            id: "conn-openai".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "OpenAI".to_owned(),
            email: None,
            priority: 1,
            is_active: true,
            data: json!({"baseUrl": format!("http://upstream.example:{upstream_port}/v1"), "apiKey": "upstream-key"}),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    db.update_api_key_metadata(
        "key-dashboard",
        None,
        None,
        None,
        None,
        [None, None, None, None, Some(Some(1))],
    )
    .await
    .unwrap();
    let login_response = login(&router, PASSWORD).await;
    assert_eq!(login_response.status(), StatusCode::OK);
    let cookie = cookie_from(&login_response);
    let csrf = csrf_for(&router, &cookie).await;
    let dashboard = tokio::spawn({
        let router = router.clone();
        let cookie = cookie.clone();
        let csrf = csrf.clone();
        async move {
            router
                .oneshot(authed_request(
                    Method::POST,
                    "/api/dashboard/chat/completions",
                    &cookie,
                    &csrf,
                    r#"{"apiKeyId":"key-dashboard","model":"openai/gpt-primary","messages":[{"role":"user","content":"hi"}]}"#,
                ))
                .await
                .unwrap()
        }
    });
    timeout(Duration::from_secs(5), entered_rx)
        .await
        .expect("dashboard request did not reach cleanup barrier")
        .unwrap();

    let blocked = router
        .clone()
        .oneshot(request_with_token("openai/gpt-primary", "sk-dashboard"))
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(hits.lock().unwrap().len(), 1);

    release_tx.send(()).unwrap();
    let first = timeout(Duration::from_secs(5), dashboard)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let _ = to_bytes(first.into_body(), 65536).await.unwrap();
    let admitted = timeout(Duration::from_secs(5), async {
        loop {
            let response = router
                .clone()
                .oneshot(request_with_token("openai/gpt-primary", "sk-dashboard"))
                .await
                .unwrap();
            if response.status() != StatusCode::TOO_MANY_REQUESTS {
                break response;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(admitted.status(), StatusCode::OK);
    assert_eq!(hits.lock().unwrap().len(), 2);

    upstream.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn concurrent_fallback_cleanup_holds_admission_until_upstream_termination_ack() {
    use std::{sync::Arc, time::Duration};
    use tokio::{sync::oneshot, time::timeout};

    let primary_body = json!({
        "id": "chatcmpl-primary",
        "object": "chat.completion",
        "model": "gpt-primary",
        "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"}, "finish_reason": "stop"}],
        "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
    })
    .to_string();
    let primary_response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        primary_body.len(),
        primary_body
    );
    let (primary_port, primary_hits, primary_server) = spawn_http_script_server(vec![
        "HTTP/1.1 401 Unauthorized\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
        primary_response,
    ])
    .await;
    let body = json!({
        "id": "msg-fallback",
        "type": "message",
        "role": "assistant",
        "model": "claude-sonnet",
        "content": [{"type": "text", "text": "ok"}],
        "stop_reason": "end_turn",
        "usage": {"input_tokens": 1, "output_tokens": 1}
    })
    .to_string();
    let fallback_response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let (fallback_port, fallback_hits, fallback_server) =
        spawn_http_script_server(vec![fallback_response]).await;
    let (entered_tx, entered_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    let barrier = Arc::new(std::sync::Mutex::new(Some((entered_tx, release_rx))));
    let (root, db, keys, router) = setup_outbound_db_router_with_barrier(
        "t3-fallback-concurrent-cleanup",
        95,
        1_765_325_000,
        "127.0.0.1:4315",
        vec![localhost_entry("rl.example"), localhost_entry("cl.example")],
        vec![primary_port, fallback_port],
        Some(barrier),
    )
    .await;
    seed_fallback_fixture(&db, keys.as_ref(), primary_port, fallback_port).await;
    db.update_api_key_metadata(
        "k-pub",
        None,
        None,
        None,
        None,
        [None, None, None, None, Some(Some(1))],
    )
    .await
    .unwrap();

    let first = tokio::spawn(router.clone().oneshot(request("smart")));
    timeout(Duration::from_secs(5), entered_rx)
        .await
        .expect("fallback termination did not reach the barrier")
        .unwrap();
    let blocked = router.clone().oneshot(request("smart")).await.unwrap();
    assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(primary_hits.lock().unwrap().len(), 1);
    assert_eq!(fallback_hits.lock().unwrap().len(), 0);

    release_tx.send(()).unwrap();
    let first = timeout(Duration::from_secs(5), first)
        .await
        .expect("fallback request did not finish after termination ack")
        .unwrap()
        .unwrap();
    assert_eq!(first.status(), StatusCode::OK);
    let _ = to_bytes(first.into_body(), 65536).await.unwrap();

    let admitted = timeout(Duration::from_secs(5), async {
        loop {
            let response = router.clone().oneshot(request("smart")).await.unwrap();
            if response.status() != StatusCode::TOO_MANY_REQUESTS {
                break response;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("admission did not recover after fallback termination ack");
    assert_eq!(admitted.status(), StatusCode::OK);
    let _ = to_bytes(admitted.into_body(), 65536).await.unwrap();
    assert_eq!(primary_hits.lock().unwrap().len(), 2);
    assert_eq!(fallback_hits.lock().unwrap().len(), 1);

    primary_server.abort();
    fallback_server.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn preheader_handshake_timeout_holds_admission_until_connection_termination() {
    preheader_failure_holds_admission(true).await;
}

#[tokio::test]
async fn preheader_send_error_holds_admission_until_connection_termination() {
    preheader_failure_holds_admission(false).await;
}

async fn preheader_failure_holds_admission(timeout_failure: bool) {
    use std::{
        sync::{Arc, Mutex},
        time::Duration,
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        sync::oneshot,
        time::timeout,
    };

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let dispatches = Arc::new(AtomicUsize::new(0));
    let server_dispatches = dispatches.clone();
    let (seen_tx, seen_rx) = oneshot::channel();
    let (close_tx, close_rx) = oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0; 4096];
        assert!(socket.read(&mut buf).await.unwrap() > 0);
        server_dispatches.fetch_add(1, Ordering::SeqCst);
        seen_tx.send(()).unwrap();
        let _ = close_rx.await;
        drop(socket);
        let (mut next, _) = listener.accept().await.unwrap();
        assert!(next.read(&mut buf).await.unwrap() > 0);
        server_dispatches.fetch_add(1, Ordering::SeqCst);
        let body = json!({"id":"chatcmpl-recovered","object":"chat.completion","model":"gpt-primary","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}]}).to_string();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        next.write_all(response.as_bytes()).await.unwrap();
    });
    let (entered_tx, entered_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    let barrier = Arc::new(Mutex::new(Some((entered_tx, release_rx))));
    let config = OutboundClientConfig {
        request_timeout: if timeout_failure {
            Duration::from_millis(100)
        } else {
            Duration::from_secs(5)
        },
        ..OutboundClientConfig::default()
    };
    let (root, db, keys, router) = setup_outbound_db_router_with_config(
        "t3-preheader-error",
        93,
        1_765_325_000,
        "127.0.0.1:4313",
        vec![localhost_entry("rl.example"), localhost_entry("cl.example")],
        vec![port],
        Some(barrier),
        config,
    )
    .await;
    seed_fallback_fixture(&db, keys.as_ref(), port, port).await;
    db.update_api_key_metadata(
        "k-pub",
        None,
        None,
        None,
        None,
        [None, None, None, None, Some(Some(1))],
    )
    .await
    .unwrap();
    let first = tokio::spawn(router.clone().oneshot(request("openai/gpt-primary")));
    timeout(Duration::from_secs(5), seen_rx)
        .await
        .unwrap()
        .unwrap();
    let mut close_tx = Some(close_tx);
    if !timeout_failure {
        close_tx.take().unwrap().send(()).unwrap();
    }
    timeout(Duration::from_secs(5), entered_rx)
        .await
        .expect("cleanup was not reached")
        .unwrap();
    let response = router
        .clone()
        .oneshot(request("openai/gpt-primary"))
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    release_tx.send(()).unwrap();
    let response = timeout(Duration::from_secs(5), first)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let expected = if timeout_failure {
        StatusCode::GATEWAY_TIMEOUT
    } else {
        StatusCode::BAD_GATEWAY
    };
    assert_eq!(response.status(), expected);
    let _ = to_bytes(response.into_body(), 65536).await.unwrap();
    if timeout_failure {
        close_tx.take().unwrap().send(()).unwrap();
    }
    let recovered = timeout(Duration::from_secs(5), async {
        loop {
            let response = router
                .clone()
                .oneshot(request("openai/gpt-primary"))
                .await
                .unwrap();
            if response.status() != StatusCode::TOO_MANY_REQUESTS {
                break response;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("admission did not recover after termination ack");
    assert_eq!(recovered.status(), StatusCode::OK);
    let _ = to_bytes(recovered.into_body(), 65536).await.unwrap();
    assert_eq!(dispatches.load(Ordering::SeqCst), 2);
    server.await.unwrap();
    db.close().await;
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn cancellation_while_permit_release_pending_preserves_concurrent_admission() {
    use tokio::{
        sync::{Notify, oneshot},
        time::{Duration, timeout},
    };

    let body = json!({"id":"chatcmpl-release","object":"chat.completion","model":"gpt-primary","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}]}).to_string();
    let upstream_response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        body.len(),
        body
    );
    let (port, hits, server) =
        spawn_http_script_server(vec![upstream_response.clone(), upstream_response]).await;
    let (root, db, keys, _) = setup_outbound_db_router(
        "t3-release-gate",
        96,
        1_765_325_000,
        "127.0.0.1:4317",
        vec![localhost_entry("rl.example"), localhost_entry("cl.example")],
        vec![port],
    )
    .await;
    seed_fallback_fixture(&db, keys.as_ref(), port, port).await;
    db.update_api_key_metadata(
        "k-pub",
        None,
        None,
        None,
        None,
        [None, None, None, None, Some(Some(1))],
    )
    .await
    .unwrap();
    let (entered_tx, entered_rx) = oneshot::channel();
    let release = Arc::new(Notify::new());
    let releases = Arc::new(AtomicUsize::new(0));
    let limiter = Arc::new(PendingReleaseLimiter {
        active: Arc::new(AtomicUsize::new(0)),
        entered: Mutex::new(Some(entered_tx)),
        release: release.clone(),
        releases: releases.clone(),
    });
    let router = test_router_with_limiter(db.clone(), keys.clone(), port, limiter);
    let caller = tokio::spawn({
        let router = router.clone();
        async move {
            let response = router.oneshot(request("openai/gpt-primary")).await.unwrap();
            assert_eq!(response.status(), StatusCode::OK);
            let _ = to_bytes(response.into_body(), 65536).await.unwrap();
            std::future::pending::<()>().await;
        }
    });
    timeout(Duration::from_secs(5), entered_rx)
        .await
        .unwrap()
        .unwrap();
    caller.abort();
    assert!(caller.await.unwrap_err().is_cancelled());
    let blocked = router
        .clone()
        .oneshot(request("openai/gpt-primary"))
        .await
        .unwrap();
    assert_eq!(blocked.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(hits.lock().unwrap().len(), 1);
    assert_eq!(releases.load(Ordering::SeqCst), 0);
    release.notify_one();
    let admitted = timeout(Duration::from_secs(5), async {
        loop {
            let response = router
                .clone()
                .oneshot(request("openai/gpt-primary"))
                .await
                .unwrap();
            if response.status() != StatusCode::TOO_MANY_REQUESTS {
                break response;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("release did not restore admission");
    assert_eq!(admitted.status(), StatusCode::OK);
    assert_eq!(releases.load(Ordering::SeqCst), 1);
    assert_eq!(hits.lock().unwrap().len(), 2);
    let _ = to_bytes(admitted.into_body(), 65536).await.unwrap();
    release.notify_one();
    server.await.unwrap();
    db.close().await;
    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn preheader_cancel_holds_admission_until_connection_termination() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    use tokio::{
        io::{AsyncReadExt, AsyncWriteExt},
        net::TcpListener,
        sync::oneshot,
        time::{Duration, timeout},
    };

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let dispatches = Arc::new(AtomicUsize::new(0));
    let server_dispatches = dispatches.clone();
    let (request_seen, seen) = oneshot::channel();
    let server = tokio::spawn(async move {
        let (mut first, _) = listener.accept().await.unwrap();
        let mut buf = [0; 4096];
        let _bytes_read = first.read(&mut buf).await.unwrap();
        server_dispatches.fetch_add(1, Ordering::SeqCst);
        let _ = request_seen.send(());
        let (mut next, _) = listener.accept().await.unwrap();
        let _bytes_read = next.read(&mut buf).await.unwrap();
        server_dispatches.fetch_add(1, Ordering::SeqCst);
        let body = json!({"id":"chatcmpl-test","object":"chat.completion","model":"gpt-primary","choices":[{"index":0,"message":{"role":"assistant","content":"ok"},"finish_reason":"stop"}]}).to_string();
        let response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        next.write_all(response.as_bytes()).await.unwrap();
    });
    let (entered_tx, entered_rx) = oneshot::channel();
    let (release_tx, release_rx) = oneshot::channel();
    let barrier = std::sync::Arc::new(std::sync::Mutex::new(Some((entered_tx, release_rx))));
    let (root, db, keys, router) = setup_outbound_db_router_with_barrier(
        "t3-preheader",
        92,
        1_765_325_000,
        "127.0.0.1:4312",
        vec![localhost_entry("rl.example"), localhost_entry("cl.example")],
        vec![port],
        Some(barrier),
    )
    .await;
    seed_fallback_fixture(&db, keys.as_ref(), port, port).await;
    db.update_api_key_metadata(
        "k-pub",
        None,
        None,
        None,
        None,
        [None, None, None, None, Some(Some(1))],
    )
    .await
    .unwrap();
    let first = tokio::spawn(router.clone().oneshot(request("smart")));
    seen.await.unwrap();
    first.abort();
    let _ = first.await;
    entered_rx.await.unwrap();
    let second = router.clone().oneshot(request("smart")).await.unwrap();
    assert_eq!(second.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(!second.headers().contains_key(RETRY_AFTER));
    assert_eq!(dispatches.load(Ordering::SeqCst), 1);
    let _ = release_tx.send(());
    let third = timeout(Duration::from_secs(5), async {
        loop {
            let response = router
                .clone()
                .oneshot(request("openai/gpt-primary"))
                .await
                .unwrap();
            if response.status() != StatusCode::TOO_MANY_REQUESTS {
                break response;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("admission did not recover after connection termination");
    assert_eq!(third.status(), StatusCode::OK);
    let _ = to_bytes(third.into_body(), 65536).await.unwrap();
    assert_eq!(dispatches.load(Ordering::SeqCst), 2);
    server.await.unwrap();
    db.close().await;
    let _ = std::fs::remove_dir_all(root);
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
    assert!(
        crate::shared::console_log::console_log()
            .snapshot()
            .iter()
            .any(|e| e.status == Some(429) && e.message.contains("ditolak limit lokal")),
        "local 429 must be logged to the console"
    );
    assert_eq!(hits1.lock().unwrap().len(), 1);
    assert_eq!(hits2.lock().unwrap().len(), 1);
    h1.abort();
    h2.abort();
    db.close().await;
    let _ = std::fs::remove_dir_all(root);
}
