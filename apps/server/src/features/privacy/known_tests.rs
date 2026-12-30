// Assertions here compare booleans and counts only, so a failure never prints a secret.

use serde_json::json;

use super::Category;
use super::known::{KnownCredentials, RULE_ID};
use crate::db::{Database, ProviderConnectionInput};
use crate::features::models::candidate_repo::DecryptedConnection;
use crate::keys::InMemoryKeyProvider;
use crate::translate::{ContentPart, NormalizedChatRequest, NormalizedMessage};

const PROVIDER_SECRET: &str = "prov-secret-0123456789abcdef";
const GATEWAY_KEY: &str = "sk-0123456789ab-cdef01234567-89abcdef0123";
const UNKNOWN_GATEWAY_KEY: &str = "sk-aaaaaaaaaaaa-bbbbbbbbbbbb-cccccccccccc";

fn connection(data: serde_json::Value) -> DecryptedConnection {
    DecryptedConnection {
        id: "c1".into(),
        provider: "openai".into(),
        data,
    }
}

fn tool_result_request(text: &str) -> NormalizedChatRequest {
    NormalizedChatRequest {
        model: "m".into(),
        system: None,
        messages: vec![NormalizedMessage {
            role: "tool".into(),
            content: ContentPart::from_text(format!("output follows {text} end")),
            reasoning_content: None,
            tool_calls: Vec::new(),
            tool_call_id: Some("t1".into()),
        }],
        tools: Vec::new(),
        stream: false,
        temperature: None,
        max_tokens: None,
    }
}

fn unique_dir(name: &str) -> std::path::PathBuf {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    std::fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-known-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ))
}

#[test]
fn provider_key_in_tool_result_is_one_finding() {
    let known =
        KnownCredentials::from_connections(&[connection(json!({"apiKey": PROVIDER_SECRET}))]);
    let findings = known.scan_request(&tool_result_request(PROVIDER_SECRET));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].category, Category::Credential);
    assert_eq!(&*findings[0].rule_id, RULE_ID);
    assert_eq!(findings[0].range.len(), PROVIDER_SECRET.len());
}

#[test]
fn same_value_twice_is_two_findings() {
    let known =
        KnownCredentials::from_connections(&[connection(json!({"apiKey": PROVIDER_SECRET}))]);
    let text = format!("{PROVIDER_SECRET} and {PROVIDER_SECRET}");
    assert_eq!(known.scan_request(&tool_result_request(&text)).len(), 2);
}

#[test]
fn short_value_is_ignored() {
    let known = KnownCredentials::from_connections(&[connection(json!({"apiKey": "short-12345"}))]);
    assert!(known.is_empty());
    assert!(
        known
            .scan_request(&tool_result_request("short-12345"))
            .is_empty()
    );
}

#[test]
fn no_connections_is_empty() {
    let known = KnownCredentials::from_connections(&[]);
    assert!(known.is_empty());
    assert!(
        known
            .scan_request(&tool_result_request(PROVIDER_SECRET))
            .is_empty()
    );
}

#[test]
fn only_sensitive_fields_are_secrets() {
    let known = KnownCredentials::from_connections(&[connection(json!({
        "baseUrl": "https://api.example.test/v1/long-url",
        "name": "a-long-connection-name",
        "oauth": {"accessToken": PROVIDER_SECRET}
    }))]);
    assert!(
        known
            .scan_request(&tool_result_request("https://api.example.test/v1/long-url"))
            .is_empty()
    );
    assert!(
        known
            .scan_request(&tool_result_request("a-long-connection-name"))
            .is_empty()
    );
    assert_eq!(
        known
            .scan_request(&tool_result_request(PROVIDER_SECRET))
            .len(),
        1
    );
}

#[tokio::test]
async fn inactive_connection_key_is_not_loaded() {
    let root = unique_dir("inactive");
    let db = Database::open(&root).await.unwrap();
    let keys = InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    for (id, active, secret) in [
        ("on", true, PROVIDER_SECRET),
        ("off", false, "inactive-secret-0123456789"),
    ] {
        db.upsert_provider_connection(
            &keys,
            &ProviderConnectionInput {
                id: id.into(),
                provider: "openai-compatible".into(),
                auth_type: "apikey".into(),
                name: id.into(),
                email: None,
                priority: 1,
                is_active: active,
                data: json!({"baseUrl": "https://example.test/v1", "apiKey": secret}),
                created_at: "2026-12-09T00:00:00Z".into(),
                updated_at: "2026-12-09T00:00:00Z".into(),
            },
        )
        .await
        .unwrap();
    }
    let connections = db.load_active_connections_decrypted(&keys).await.unwrap();
    let known = KnownCredentials::from_connections(&connections);
    assert_eq!(
        known
            .scan_request(&tool_result_request(PROVIDER_SECRET))
            .len(),
        1
    );
    assert!(
        known
            .scan_request(&tool_result_request("inactive-secret-0123456789"))
            .is_empty()
    );
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}

#[tokio::test]
async fn gateway_key_needs_hash_in_database() {
    let root = unique_dir("gateway");
    let db = Database::open(&root).await.unwrap();
    let keys = InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    db.insert_api_key(&keys, "k-1", GATEWAY_KEY, "Main", "2026-12-10T00:00:00Z")
        .await
        .unwrap();

    let known_req = tool_result_request(GATEWAY_KEY);
    let mut known = KnownCredentials::from_connections(&[]);
    known.confirm_gateway_keys(&db, &known_req).await.unwrap();
    assert_eq!(known.scan_request(&known_req).len(), 1);

    let unknown_req = tool_result_request(UNKNOWN_GATEWAY_KEY);
    let mut known = KnownCredentials::from_connections(&[]);
    known.confirm_gateway_keys(&db, &unknown_req).await.unwrap();
    assert!(known.scan_request(&unknown_req).is_empty());

    // Without the lookup step nothing is confirmed, so nothing is reported.
    let unconfirmed = KnownCredentials::from_connections(&[]);
    assert!(unconfirmed.scan_request(&known_req).is_empty());

    // A longer token that merely contains the key text is not a key.
    let embedded = tool_result_request(&format!("x{GATEWAY_KEY}0"));
    let mut known = KnownCredentials::from_connections(&[]);
    known.confirm_gateway_keys(&db, &embedded).await.unwrap();
    assert!(known.scan_request(&embedded).is_empty());
    db.close().await;
    let _ = std::fs::remove_dir_all(&root);
}
