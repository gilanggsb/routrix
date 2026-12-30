//! A URL whose host does not resolve must say so, not blame the upstream.

use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
};

use axum::http::{Method, StatusCode};
use serde_json::json;
use tower::ServiceExt;

use super::helpers::{
    PASSWORD, auth_config, authed_request, cookie_from, csrf_for, login, response_json,
    temp_test_dir,
};
use crate::{
    api::{ManualClock, production_router_with_outbound},
    auth::CookieTransport,
    db::Database,
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
    outbound::{BoxFuture, DnsResolver, OutboundClient, OutboundError},
};

/// Knows one host. Any other fails like the system resolver does.
struct OneHostResolver;

impl DnsResolver for OneHostResolver {
    fn resolve<'a>(
        &'a self,
        host: &'a str,
        _port: u16,
    ) -> BoxFuture<'a, Result<Vec<IpAddr>, OutboundError>> {
        Box::pin(async move {
            if host == "home.example.test" {
                Ok(vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))])
            } else {
                Err(OutboundError::DnsFailed)
            }
        })
    }
}

const KNOWN: &str = "https://home.example.test/v1";
const UNKNOWN: &str = "https://missing.example.test/v1";

#[tokio::test]
async fn unknown_host_is_named_as_the_problem() {
    let root = temp_test_dir("provider-url-unknown-host");
    let db = Arc::new(Database::open(&root).await.unwrap());
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [0x72; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();
    let router = production_router_with_outbound(
        Some(auth_config(CookieTransport::LoopbackHttp)),
        Some(db.clone()),
        Some(keys),
        Arc::new(OutboundClient::new(Arc::new(OneHostResolver)).unwrap()),
        Arc::new(ManualClock::new(1_765_340_000)),
    )
    .layer(axum::extract::connect_info::MockConnectInfo(
        std::net::SocketAddr::from(([127, 0, 0, 1], 4320)),
    ));
    let cookie = cookie_from(&login(&router, PASSWORD).await);
    let csrf = csrf_for(&router, &cookie).await;

    let node = |base_url: &str| json!({"id": "node-1", "type": "openai-compatible", "name": "Node", "baseUrl": base_url});
    let connection =
        json!({"id": "conn-1", "provider": "openai", "name": "Conn", "data": {"baseUrl": UNKNOWN}});
    let created = router
        .clone()
        .oneshot(authed_request(
            Method::POST,
            "/api/provider-nodes",
            &cookie,
            &csrf,
            &node(KNOWN).to_string(),
        ))
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);

    for (method, uri, body) in [
        (Method::PUT, "/api/provider-nodes/node-1", node(UNKNOWN)),
        (Method::POST, "/api/providers", connection),
        (
            Method::POST,
            "/api/providers/validate",
            json!({"baseUrl": UNKNOWN}),
        ),
    ] {
        let response = router
            .clone()
            .oneshot(authed_request(
                method,
                uri,
                &cookie,
                &csrf,
                &body.to_string(),
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::BAD_GATEWAY, "{uri}");
        assert_eq!(
            response_json(response).await,
            json!({"error": "Could not find this host. Check the URL."}),
            "{uri}"
        );
    }
    let stored = db.get_provider_node("node-1").await.unwrap().unwrap();
    assert_eq!(stored.data["baseUrl"], KNOWN);

    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
