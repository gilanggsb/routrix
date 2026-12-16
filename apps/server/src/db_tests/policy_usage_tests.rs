use std::fs;

use serde_json::json;

use crate::{
    db::{
        ApiKeyInput, ComboInput, Database, DbError, ProviderConnectionInput, ProviderNodeInput,
        ProxyPoolInput,
    },
    keys::InMemoryKeyProvider,
    translate::FormatLabel,
};

use super::unique_dir;

#[tokio::test]
async fn api_key_usage_isolated_and_durable() {
    use crate::db::UsageRecordInput;

    let root = unique_dir("key-usage-durability");
    let db = Database::open(&root).await.unwrap();
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    for (key, tokens) in [("a", 11), ("b", 23), ("a", 7)] {
        db.record_usage_and_detail(&UsageRecordInput {
            timestamp: "2026-12-10T00:00:00Z".into(),
            date_key: "2026-12-10".into(),
            provider: None,
            model: None,
            connection_id: None,
            api_key_id: Some(key.into()),
            endpoint: None,
            prompt_tokens: tokens,
            completion_tokens: 1,
            cached_tokens: 0,
            cost: 0.0,
            meta: None,
            detail_id: format!("{key}-{tokens}"),
            status: 200,
            detail_data: json!({}),
        })
        .await
        .unwrap();
    }
    db.close().await;
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    let a = db.read_api_key_usage("a", "2026-12-10").await.unwrap();
    let b = db.read_api_key_usage("b", "2026-12-10").await.unwrap();
    assert_eq!(
        (a.daily_tokens, a.monthly_tokens, a.lifetime_tokens),
        (20, 20, 20)
    );
    assert_eq!(
        (b.daily_tokens, b.monthly_tokens, b.lifetime_tokens),
        (24, 24, 24)
    );

    // Export + re-import rebuilds apiKeyUsage deterministically from usageHistory.
    let bundle = db.export_database(&keys_provider_for_test()).await;
    assert!(bundle.is_ok());
    let bundle = bundle.unwrap();
    let root2 = unique_dir("key-usage-import-rebuild");
    let db2 = Database::open(&root2).await.unwrap();
    db2.migrate(&keys).await.unwrap();
    db2.import_database(&keys_provider_for_test(), &bundle)
        .await
        .unwrap();
    let a2 = db2.read_api_key_usage("a", "2026-12-10").await.unwrap();
    assert_eq!(
        (a2.daily_tokens, a2.monthly_tokens, a2.lifetime_tokens),
        (20, 20, 20)
    );
    // Missing/pruned history leaves aggregate at zero rather than fabricating totals.
    let missing = db2
        .read_api_key_usage("missing", "2026-12-10")
        .await
        .unwrap();
    assert_eq!(
        (
            missing.daily_tokens,
            missing.monthly_tokens,
            missing.lifetime_tokens
        ),
        (0, 0, 0)
    );
    db2.close().await;
    let _ = fs::remove_dir_all(&root2);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

fn keys_provider_for_test() -> InMemoryKeyProvider {
    InMemoryKeyProvider::single(1, [41u8; 32]).unwrap()
}

#[tokio::test]
async fn api_key_limit_metadata_defaults_apply_after_reopen() {
    let root = unique_dir("api-key-limit-defaults");
    let keys = InMemoryKeyProvider::single(1, [42u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    db.insert_api_key(
        &keys,
        "key-id",
        "fixture-value",
        "name",
        "2026-01-01T00:00:00Z",
    )
    .await
    .unwrap();
    db.close().await;
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    let metadata = db.get_api_key_metadata("key-id").await.unwrap().unwrap();
    for field in ["dailyTokenLimit", "monthlyTokenLimit", "lifetimeTokenLimit"] {
        assert!(
            metadata.get(field).is_some_and(|value| value.is_null()),
            "missing {field}"
        );
    }
    assert_eq!(metadata["rpmLimit"], 120);
    assert_eq!(metadata["concurrentLimit"], 10);
    // An explicit update to null still means unlimited.
    let updated = db
        .update_api_key_metadata(
            "key-id",
            None,
            None,
            None,
            None,
            [None, None, None, Some(None), Some(None)],
        )
        .await
        .unwrap()
        .unwrap();
    assert!(updated["rpmLimit"].is_null());
    assert!(updated["concurrentLimit"].is_null());
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn save_boundaries_reject_unsafe_urls_in_nodes_pools_and_connections() {
    let root = unique_dir("ssrf-save-boundaries");
    let keys = InMemoryKeyProvider::single(1, [21u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();

    for bad_url in [
        "http://127.0.0.1/v1",
        "http://localhost/v1",
        "http://localhost./v1",
        "http://169.254.169.254/latest/meta-data/",
        "http://[::1]/v1",
        "https://user:pass@93.184.216.34/v1",
        "file:///etc/passwd",
    ] {
        let err_node = db
            .upsert_provider_node(
                &keys,
                &ProviderNodeInput {
                    id: "node-bad".to_owned(),
                    node_type: "openai-compatible".to_owned(),
                    name: "Bad Node".to_owned(),
                    data: json!({ "baseUrl": bad_url }),
                    created_at: "2026-12-09T00:00:00Z".to_owned(),
                    updated_at: "2026-12-09T00:00:00Z".to_owned(),
                },
            )
            .await
            .unwrap_err();
        assert_eq!(err_node, DbError::InvalidInput, "node accepted {bad_url}");

        let err_pool = db
            .upsert_proxy_pool(
                &keys,
                &ProxyPoolInput {
                    id: "pool-bad".to_owned(),
                    is_active: true,
                    test_status: None,
                    data: json!({ "proxyUrl": bad_url }),
                    created_at: "2026-12-09T00:00:00Z".to_owned(),
                    updated_at: "2026-12-09T00:00:00Z".to_owned(),
                },
            )
            .await
            .unwrap_err();
        assert_eq!(err_pool, DbError::InvalidInput, "pool accepted {bad_url}");

        let err_conn = db
            .upsert_provider_connection(
                &keys,
                &ProviderConnectionInput {
                    id: "conn-bad".to_owned(),
                    provider: "openai-compatible".to_owned(),
                    auth_type: "apikey".to_owned(),
                    name: "bad".to_owned(),
                    email: None,
                    priority: 1,
                    is_active: true,
                    data: json!({ "baseUrl": bad_url, "apiKey": "secret" }),
                    created_at: "2026-12-09T00:00:00Z".to_owned(),
                    updated_at: "2026-12-09T00:00:00Z".to_owned(),
                },
            )
            .await
            .unwrap_err();
        assert_eq!(err_conn, DbError::InvalidInput, "conn accepted {bad_url}");
    }

    // Valid public literal node succeeds.
    db.upsert_provider_node(
        &keys,
        &ProviderNodeInput {
            id: "node-ok".to_owned(),
            node_type: "openai-compatible".to_owned(),
            name: "Public Node".to_owned(),
            data: json!({ "baseUrl": "https://api.example.com/v1" }),
            created_at: "2026-12-09T00:00:00Z".to_owned(),
            updated_at: "2026-12-09T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    assert_eq!(db.list_provider_nodes().await.unwrap().len(), 1);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn api_key_verification_and_restricted_model_policy() {
    let root = unique_dir("api-key-policy");
    let keys = InMemoryKeyProvider::single(1, [51u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();

    db.upsert_api_key(
        &keys,
        &ApiKeyInput {
            id: "k-active".to_owned(),
            plaintext_key: "sk-restricted-123".to_owned(),
            name: "Restricted Key".to_owned(),
            machine_id: None,
            is_active: true,
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            access_restricted: true,
            access_allow: Some(json!(["openai/*", "fast"]).to_string()),
        },
    )
    .await
    .unwrap();

    db.upsert_api_key(
        &keys,
        &ApiKeyInput {
            id: "k-disabled".to_owned(),
            plaintext_key: "sk-disabled-999".to_owned(),
            name: "Disabled Key".to_owned(),
            machine_id: None,
            is_active: false,
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            access_restricted: false,
            access_allow: None,
        },
    )
    .await
    .unwrap();

    let rec = db
        .resolve_api_key_for_request("sk-restricted-123")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(rec.id, "k-active");
    assert!(rec.allows_model("openai/gpt-4o"));
    assert!(rec.allows_model("fast"));
    assert!(!rec.allows_model("claude/claude-sonnet"));

    assert!(
        db.resolve_api_key_for_request("sk-disabled-999")
            .await
            .unwrap()
            .is_none()
    );
    assert!(
        db.resolve_api_key_for_request("sk-wrong")
            .await
            .unwrap()
            .is_none()
    );

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn combo_fallback_and_alias_resolution() {
    let root = unique_dir("combo-alias-resolve");
    let keys = InMemoryKeyProvider::single(1, [52u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();

    db.set_alias("smart-chat", "primary-combo").await.unwrap();
    db.upsert_combo(&ComboInput {
        id: "combo-1".to_owned(),
        name: "primary-combo".to_owned(),
        kind: "fallback".to_owned(),
        models: json!(["openai/gpt-4o", "claude/claude-sonnet"]),
        created_at: "2026-12-10T00:00:00Z".to_owned(),
        updated_at: "2026-12-10T00:00:00Z".to_owned(),
    })
    .await
    .unwrap();

    db.upsert_provider_connection(
        &keys,
        &ProviderConnectionInput {
            id: "conn-oa-1".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "OpenAI High Priority".to_owned(),
            email: None,
            priority: 10,
            is_active: true,
            data: json!({ "baseUrl": "https://oa.example/v1", "apiKey": "oa-secret" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    db.upsert_provider_connection(
        &keys,
        &ProviderConnectionInput {
            id: "conn-cl-1".to_owned(),
            provider: "claude".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Claude Secondary".to_owned(),
            email: None,
            priority: 5,
            is_active: true,
            data: json!({ "baseUrl": "https://cl.example/v1", "apiKey": "cl-secret" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();

    let candidates = db
        .resolve_execution_candidates(&keys, "smart-chat")
        .await
        .unwrap();
    assert_eq!(candidates.len(), 2);
    assert_eq!(candidates[0].connection_id, "conn-oa-1");
    assert_eq!(candidates[0].upstream_model, "gpt-4o");
    assert_eq!(candidates[0].format, FormatLabel::OpenAi);
    assert_eq!(candidates[1].connection_id, "conn-cl-1");
    assert_eq!(candidates[1].upstream_model, "claude-sonnet");
    assert_eq!(candidates[1].format, FormatLabel::Claude);
    assert!(!format!("{:?}", candidates[0]).contains("oa-secret"));

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}
