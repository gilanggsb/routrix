//! A session without the dashboard password must not be able to send a stored
//! provider secret to another origin.

use std::{
    net::{IpAddr, Ipv4Addr},
    sync::Arc,
};

use axum::{
    Router,
    http::{HeaderValue, Method, StatusCode},
};
use serde_json::{Value, json};
use tower::ServiceExt;

use super::helpers::{
    CLI_TOKEN, PASSWORD, authed_request, cookie_from, csrf_for, localhost_entry, login,
    response_json, setup_outbound_db_router, spawn_http_script_server,
};
use crate::{
    db::Database,
    keys::ExternalKeyProvider,
    shared::http::{CLI_TOKEN_HEADER, REAUTH_PASSWORD_HEADER},
};

const HOME: &str = "https://home.example.test/v1";
const AWAY: &str = "https://away.example.test/v1";

struct Fixture {
    root: std::path::PathBuf,
    db: Arc<Database>,
    keys: Arc<dyn ExternalKeyProvider>,
    router: Router,
    cookie: String,
    csrf: String,
}

impl Fixture {
    async fn new(name: &str) -> Self {
        Self::with_network(name, vec![], vec![]).await
    }

    async fn with_network(name: &str, extra_hosts: Vec<(&str, IpAddr)>, ports: Vec<u16>) -> Self {
        let public = IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34));
        let mut hosts = vec![
            ("home.example.test", public),
            ("away.example.test", public),
            ("api.openai.com", public),
        ];
        hosts.extend(extra_hosts);
        let (root, db, keys, router) =
            setup_outbound_db_router(name, 0x71u8, 1_765_340_000, "127.0.0.1:4320", hosts, ports)
                .await;
        let cookie = cookie_from(&login(&router, PASSWORD).await);
        let csrf = csrf_for(&router, &cookie).await;
        Self {
            root,
            db,
            keys,
            router,
            cookie,
            csrf,
        }
    }

    async fn send(
        &self,
        method: Method,
        uri: &str,
        body: &Value,
        reauth: Option<(&'static str, &str)>,
    ) -> (StatusCode, Value) {
        let mut request = authed_request(method, uri, &self.cookie, &self.csrf, &body.to_string());
        if let Some((name, value)) = reauth {
            request
                .headers_mut()
                .insert(name, HeaderValue::from_str(value).unwrap());
        }
        let response = self.router.clone().oneshot(request).await.unwrap();
        let status = response.status();
        (status, response_json(response).await)
    }

    async fn create_connection(&self, id: &str, provider: &str, active: bool, data: Value) {
        let body = json!({
            "id": id, "provider": provider, "name": id, "isActive": active, "data": data
        });
        let (status, _) = self.send(Method::POST, "/api/providers", &body, None).await;
        assert_eq!(status, StatusCode::CREATED);
    }

    async fn create_node(&self, id: &str, base_url: &str) {
        let (status, _) = self
            .send(
                Method::POST,
                "/api/provider-nodes",
                &node_body(id, base_url),
                None,
            )
            .await;
        assert_eq!(status, StatusCode::CREATED);
    }

    /// Everything stored for a connection that a rejected write must leave alone.
    async fn connection_row(&self, id: &str) -> (String, String, Value) {
        let record = self
            .db
            .get_provider_connection_redacted(id)
            .await
            .unwrap()
            .unwrap();
        let raw = self
            .db
            .get_provider_connection_raw_data(id)
            .await
            .unwrap()
            .unwrap();
        (record.provider, record.name, raw)
    }

    async fn node_base_url(&self, id: &str) -> Option<String> {
        self.db
            .get_provider_node(id)
            .await
            .unwrap()
            .map(|node| node.data["baseUrl"].as_str().unwrap().to_owned())
    }

    /// Sends the request without and with a wrong password, asserts both are
    /// rejected, then returns so the caller can check nothing was stored.
    async fn assert_needs_password(&self, method: Method, uri: &str, body: &Value) {
        let (status, payload) = self.send(method.clone(), uri, body, None).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{uri}");
        assert_eq!(payload, json!({"error": "reauth_required"}), "{uri}");
        let wrong = Some((REAUTH_PASSWORD_HEADER, "not-the-password"));
        let (status, _) = self.send(method, uri, body, wrong).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED, "{uri}");
    }

    async fn finish(self) {
        self.db.close().await;
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

fn node_body(id: &str, base_url: &str) -> Value {
    json!({"id": id, "type": "openai-compatible", "name": id, "baseUrl": base_url})
}

fn put_body(provider: &str, data: Value) -> Value {
    json!({"provider": provider, "name": "edited", "data": data})
}

fn password() -> Option<(&'static str, &'static str)> {
    Some((REAUTH_PASSWORD_HEADER, PASSWORD))
}

#[tokio::test]
async fn connection_base_url_change_needs_password() {
    let f = Fixture::new("dest-base-url").await;
    f.create_connection(
        "c1",
        "openai",
        true,
        json!({"baseUrl": HOME, "apiKey": "sk-fixture"}),
    )
    .await;
    let before = f.connection_row("c1").await;

    for data in [
        json!({"baseUrl": AWAY}),
        json!({"baseUrl": AWAY, "apiKey": "[REDACTED]"}),
        json!({"url": AWAY}),
        json!({"providerSpecificData": {"baseUrl": AWAY}}),
        json!({"baseUrl": "http://home.example.test/v1"}),
        json!({"baseUrl": "https://home.example.test:8443/v1"}),
    ] {
        f.assert_needs_password(Method::PUT, "/api/providers/c1", &put_body("openai", data))
            .await;
        assert!(f.connection_row("c1").await == before, "row changed");
    }

    let body = put_body("openai", json!({"baseUrl": AWAY}));
    let (status, _) = f
        .send(Method::PUT, "/api/providers/c1", &body, password())
        .await;
    assert_eq!(status, StatusCode::OK);
    assert!(f.connection_row("c1").await.2["baseUrl"] == AWAY);

    let back = put_body("openai", json!({"baseUrl": HOME}));
    let cli = Some((CLI_TOKEN_HEADER, CLI_TOKEN));
    let (status, _) = f.send(Method::PUT, "/api/providers/c1", &back, cli).await;
    assert_eq!(status, StatusCode::OK);
    f.finish().await;
}

#[tokio::test]
async fn connection_provider_or_node_id_change_needs_password() {
    let f = Fixture::new("dest-provider").await;
    f.create_node("away-node", AWAY).await;
    f.create_connection("c1", "openai", true, json!({"apiKey": "sk-fixture"}))
        .await;
    let before = f.connection_row("c1").await;

    for body in [
        put_body("anthropic", json!({})),
        put_body("away-node", json!({})),
        put_body("openai", json!({"nodeId": "away-node"})),
    ] {
        f.assert_needs_password(Method::PUT, "/api/providers/c1", &body)
            .await;
        assert!(f.connection_row("c1").await == before, "row changed");
    }
    f.finish().await;
}

#[tokio::test]
async fn any_retained_secret_needs_password() {
    let f = Fixture::new("dest-retained").await;
    for (id, data) in [
        (
            "access",
            json!({"baseUrl": HOME, "accessToken": "at-fixture"}),
        ),
        (
            "nested",
            json!({"baseUrl": HOME, "token": {"accessToken": "nt-fixture"}}),
        ),
    ] {
        f.create_connection(id, "openai", false, data).await;
        let before = f.connection_row(id).await;
        let uri = format!("/api/providers/{id}");
        // A new apiKey does not remove the older token.
        let body = put_body(
            "openai",
            json!({"baseUrl": AWAY, "apiKey": "sk-new", "token": {}}),
        );
        f.assert_needs_password(Method::PUT, &uri, &body).await;
        assert!(f.connection_row(id).await == before, "row changed");
    }
    f.finish().await;
}

#[tokio::test]
async fn node_base_url_change_needs_password() {
    let f = Fixture::new("dest-node").await;
    f.create_node("n1", HOME).await;
    // Inactive connections count too.
    f.create_connection("c1", "n1", false, json!({"apiKey": "sk-fixture"}))
        .await;

    let put = json!({"type": "openai-compatible", "name": "n1", "baseUrl": AWAY});
    f.assert_needs_password(Method::PUT, "/api/provider-nodes/n1", &put)
        .await;
    assert_eq!(f.node_base_url("n1").await.as_deref(), Some(HOME));

    // POST with an existing id replaces the node.
    f.assert_needs_password(Method::POST, "/api/provider-nodes", &node_body("n1", AWAY))
        .await;
    assert_eq!(f.node_base_url("n1").await.as_deref(), Some(HOME));

    let (status, _) = f
        .send(Method::PUT, "/api/provider-nodes/n1", &put, password())
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(f.node_base_url("n1").await.as_deref(), Some(AWAY));
    f.finish().await;
}

#[tokio::test]
async fn new_node_matching_a_connection_needs_password() {
    let f = Fixture::new("dest-new-node").await;
    // Default origin before, the node's origin after.
    f.create_connection("c1", "openai", true, json!({"apiKey": "sk-fixture"}))
        .await;
    f.assert_needs_password(
        Method::POST,
        "/api/provider-nodes",
        &node_body("openai", AWAY),
    )
    .await;
    assert_eq!(f.node_base_url("openai").await, None);

    // No origin before, one after.
    f.create_connection("c2", "custom", true, json!({"apiKey": "sk-fixture"}))
        .await;
    f.assert_needs_password(
        Method::POST,
        "/api/provider-nodes",
        &node_body("custom", AWAY),
    )
    .await;
    assert_eq!(f.node_base_url("custom").await, None);
    f.finish().await;
}

#[tokio::test]
async fn node_delete_that_moves_a_key_needs_password() {
    let f = Fixture::new("dest-node-delete").await;
    f.create_node("linked", HOME).await;
    f.create_connection(
        "c1",
        "custom",
        true,
        json!({"nodeId": "linked", "apiKey": "sk-fixture"}),
    )
    .await;
    // Shadowed by nodeId, so creating it moves nothing.
    f.create_node("custom", AWAY).await;

    f.assert_needs_password(Method::DELETE, "/api/provider-nodes/linked", &json!({}))
        .await;
    assert_eq!(f.node_base_url("linked").await.as_deref(), Some(HOME));
    f.finish().await;
}

#[tokio::test]
async fn writes_that_move_no_stored_key_need_no_password() {
    let f = Fixture::new("dest-allowed").await;
    f.create_node("n1", HOME).await;
    f.create_connection("linked", "n1", true, json!({"apiKey": "sk-fixture"}))
        .await;
    f.create_connection(
        "direct",
        "openai",
        true,
        json!({"baseUrl": HOME, "apiKey": "sk-fixture"}),
    )
    .await;
    f.create_connection("keyless", "openai", true, json!({"baseUrl": HOME}))
        .await;

    for (uri, body) in [
        // Same origin, new path, explicit default port.
        (
            "/api/providers/direct",
            put_body(
                "openai",
                json!({"baseUrl": "https://HOME.example.test:443/v2"}),
            ),
        ),
        (
            "/api/provider-nodes/n1",
            json!({
                "type": "openai-compatible",
                "name": "renamed",
                "baseUrl": "https://home.example.test/v2"
            }),
        ),
        // New key, no old secret kept.
        (
            "/api/providers/direct",
            put_body("openai", json!({"baseUrl": AWAY, "apiKey": "sk-new"})),
        ),
        (
            "/api/providers/keyless",
            put_body("openai", json!({"baseUrl": AWAY})),
        ),
        // Some origin before, none after.
        ("/api/providers/linked", put_body("unknown", json!({}))),
    ] {
        let (status, _) = f.send(Method::PUT, uri, &body, None).await;
        assert_eq!(status, StatusCode::OK, "{uri}");
    }
    let (status, _) = f
        .send(Method::DELETE, "/api/provider-nodes/n1", &json!({}), None)
        .await;
    assert_eq!(status, StatusCode::OK);
    f.finish().await;
}

#[tokio::test]
async fn post_with_existing_id_does_not_carry_old_secrets() {
    let f = Fixture::new("dest-repost").await;
    let data = json!({"baseUrl": HOME, "apiKey": "sk-fixture"});
    f.create_connection("c1", "openai", true, data).await;

    let redacted = json!({
        "id": "c1", "provider": "openai", "name": "c1",
        "data": {"baseUrl": AWAY, "apiKey": "[REDACTED]"}
    });
    let (status, _) = f
        .send(Method::POST, "/api/providers", &redacted, None)
        .await;
    assert_eq!(status, StatusCode::BAD_REQUEST);

    f.create_connection("c1", "openai", true, json!({"baseUrl": AWAY}))
        .await;
    assert!(
        f.connection_row("c1").await.2.get("apiKey").is_none(),
        "secret carried over"
    );
    f.finish().await;
}

#[tokio::test]
async fn validate_uses_the_same_host_as_the_gateway() {
    let ok = "HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok".to_owned();
    let (good_port, good, good_handle) = spawn_http_script_server(vec![ok.clone()]).await;
    let (bad_port, bad, bad_handle) = spawn_http_script_server(vec![ok]).await;
    let f = Fixture::with_network(
        "dest-validate",
        vec![
            localhost_entry("good.example.test"),
            localhost_entry("bad.example.test"),
        ],
        vec![good_port, bad_port],
    )
    .await;
    f.create_node("n1", &format!("http://good.example.test:{good_port}/v1"))
        .await;
    let other = format!("http://bad.example.test:{bad_port}/v1");
    f.create_connection(
        "c1",
        "n1",
        true,
        json!({"baseUrl": null, "url": other, "apiKey": "sk-fixture"}),
    )
    .await;

    let candidates =
        f.db.resolve_execution_candidates(f.keys.as_ref(), "n1/model")
            .await
            .unwrap();
    assert!(candidates[0].base_url.contains("good.example.test"));

    let body = json!({"connectionId": "c1"});
    let (status, _) = f
        .send(Method::POST, "/api/providers/validate", &body, None)
        .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(bad.lock().unwrap().len(), 0);
    assert_eq!(good.lock().unwrap().len(), 1);

    good_handle.abort();
    bad_handle.abort();
    f.finish().await;
}

#[tokio::test]
async fn parallel_node_and_connection_updates_cannot_move_a_key() {
    let f = Fixture::new("dest-parallel").await;
    for round in 0..20 {
        let node = format!("n{round}");
        let conn = format!("c{round}");
        let provider = format!("p{round}");
        f.create_node(&node, HOME).await;
        f.create_connection(
            &conn,
            &provider,
            true,
            json!({"baseUrl": HOME, "apiKey": "sk-fixture"}),
        )
        .await;

        // Each write is harmless alone; both together would send the key away.
        let link = put_body(&provider, json!({"nodeId": node}));
        let move_node = json!({"type": "openai-compatible", "name": node, "baseUrl": AWAY});
        let conn_uri = format!("/api/providers/{conn}");
        let node_uri = format!("/api/provider-nodes/{node}");
        let (linked, moved) = tokio::join!(
            f.send(Method::PUT, &conn_uri, &link, None),
            f.send(Method::PUT, &node_uri, &move_node, None),
        );
        assert!(
            linked.0 == StatusCode::FORBIDDEN || moved.0 == StatusCode::FORBIDDEN,
            "both writes passed in round {round}"
        );

        let candidates =
            f.db.resolve_execution_candidates(f.keys.as_ref(), &format!("{provider}/model"))
                .await
                .unwrap();
        assert!(
            candidates.iter().all(|c| c.base_url == HOME),
            "key moved in round {round}"
        );
    }
    f.finish().await;
}
