use std::{
    fs,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use axum::{
    Router,
    body::{Body, to_bytes},
    http::{Method, Request, StatusCode, header},
    response::Response,
};
use ring::rand::SystemRandom;
use serde_json::{Value, json};
use server::{
    api::{ManualClock, production_router_with_outbound},
    auth::{AuthConfig, CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS},
    db::{Database, ProviderConnectionInput},
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
    outbound::{OutboundClient, StaticDnsResolver},
};
use tower::ServiceExt;

pub(super) const ORIGIN_VALUE: &str = "http://localhost:20127";
const PASSWORD: &str = "p4-integration-password";
const CLI_TOKEN: &str = "p4-integration-cli-token";

pub(super) fn unique_dir(name: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-p4-exec-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
    let _ = fs::remove_dir_all(&dir);
    dir
}

pub(super) fn test_auth_config(root: &Path) -> AuthConfig {
    let path = root.join("auth.json");
    AuthConfig::provision(
        &path,
        PASSWORD.as_bytes(),
        CLI_TOKEN.as_bytes(),
        CookieTransport::LoopbackHttp,
        ORIGIN_VALUE,
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &SystemRandom::new(),
    )
    .unwrap();
    AuthConfig::load(&path).unwrap()
}

pub(super) async fn response_json(resp: Response) -> Value {
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

pub(super) async fn build_provider_test_harness(
    root: &Path,
) -> (Arc<Database>, Arc<InMemoryKeyProvider>, Router) {
    let config = test_auth_config(root);
    let db = Arc::new(Database::open(root).await.unwrap());
    let keys = Arc::new(InMemoryKeyProvider::single(1, [66u8; 32]).unwrap());
    db.migrate(keys.as_ref()).await.unwrap();

    let resolver = Arc::new(StaticDnsResolver::new(vec![
        (
            "public-provider.example".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
        ),
        (
            "internal-dns.example".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::new(10, 0, 0, 8))],
        ),
    ]));
    let outbound = Arc::new(OutboundClient::new(resolver).unwrap());
    let key_dyn: Arc<dyn ExternalKeyProvider> = keys.clone();
    let router = production_router_with_outbound(
        Some(config),
        Some(db.clone()),
        Some(key_dyn),
        outbound,
        Arc::new(ManualClock::new(10_000)),
    )
    .layer(axum::extract::connect_info::MockConnectInfo(
        "127.0.0.1:4200".parse::<SocketAddr>().unwrap(),
    ));
    (db, keys, router)
}

pub(super) async fn login_and_provision_restricted_key(router: &Router) -> (String, String) {
    let login_res = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ORIGIN, ORIGIN_VALUE)
                .header("sec-fetch-site", "same-origin")
                .body(Body::from(
                    serde_json::to_vec(&json!({ "password": PASSWORD })).unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(login_res.status(), StatusCode::OK);
    let cookie = login_res
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned();
    let csrf_res = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/auth/csrf")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let csrf = response_json(csrf_res).await["csrfToken"]
        .as_str()
        .unwrap()
        .to_owned();

    let create_key = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/api-keys")
                .header(header::COOKIE, &cookie)
                .header("x-csrf-token", &csrf)
                .header(header::ORIGIN, ORIGIN_VALUE)
                .header("sec-fetch-site", "same-origin")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    serde_json::to_vec(&json!({
                        "id": "k-restricted",
                        "name": "Restricted",
                        "plaintextKey": "sk-p4-restricted-padded-for-min-length-32",
                        "accessRestricted": true,
                        "accessAllow": ["allowed-*"]
                    }))
                    .unwrap(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_key.status(), StatusCode::CREATED);
    let create_body = to_bytes(create_key.into_body(), 1024 * 64).await.unwrap();
    assert!(
        !String::from_utf8_lossy(&create_body)
            .contains("sk-p4-restricted-padded-for-min-length-32")
    );

    let list_keys = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/api-keys")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_keys.status(), StatusCode::OK);
    let list_keys_bytes = to_bytes(list_keys.into_body(), 1024 * 64).await.unwrap();
    assert!(
        !String::from_utf8_lossy(&list_keys_bytes)
            .contains("sk-p4-restricted-padded-for-min-length-32")
    );

    (cookie, csrf)
}

pub(super) async fn seed_internal_dns_connection(db: &Database, keys: &InMemoryKeyProvider) {
    db.upsert_provider_connection(
        keys,
        &ProviderConnectionInput {
            id: "conn-internal-dns".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Internal DNS".to_owned(),
            email: None,
            priority: 100,
            is_active: true,
            data: json!({ "baseUrl": "https://internal-dns.example/v1", "apiKey": "provider-tok" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
}
