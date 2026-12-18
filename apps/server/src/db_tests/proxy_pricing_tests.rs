use std::fs;

use serde_json::{Map, json};

use crate::{
    db::{Database, ProviderConnectionInput, ProxyPoolInput},
    keys::InMemoryKeyProvider,
    storage::open_sensitive_json_fields,
};

use super::unique_dir;

#[tokio::test]
async fn rotate_encryption_key_reseals_imported_proxy_pools_across_key_retirement() {
    let root = unique_dir("p6-rotate-proxy-pool");
    let db = Database::open(&root).await.unwrap();
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();

    let mut keys = InMemoryKeyProvider::single(1, [0x11u8; 32]).unwrap();
    db.upsert_proxy_pool(
        &keys,
        &ProxyPoolInput {
            id: "pool-rot".to_owned(),
            is_active: true,
            test_status: None,
            data: json!({
                "proxyUrl": "https://proxy.example.com:8443",
                "password": "pool-rot-secret"
            }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();

    let exported_v1 = db.export_database(&keys).await.unwrap();
    db.import_database(&keys, &exported_v1).await.unwrap();

    keys.add_version(2, [0x22u8; 32], true).unwrap();
    assert_eq!(db.rotate_encryption_key(&keys, 2, false).await.unwrap(), 1);

    let keys_v2_only = InMemoryKeyProvider::single(2, [0x22u8; 32]).unwrap();
    let exported_v2 = db.export_database(&keys_v2_only).await.unwrap();
    let encoded = serde_json::to_string(&exported_v2).unwrap();
    assert!(!encoded.contains("pool-rot-secret"));
    assert!(encoded.contains("rtxe:v1:00000002:"));

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn proxy_pool_writes_seal_at_rest_and_preserve_secrets_on_partial_update() {
    let root = unique_dir("p9-proxy-pool-preserve");
    let keys = InMemoryKeyProvider::single(1, [0x33u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();

    db.upsert_proxy_pool(
        &keys,
        &ProxyPoolInput {
            id: "pool-1".to_owned(),
            is_active: true,
            test_status: Some("ok".to_owned()),
            data: json!({
                "proxyUrl": "https://proxy.example.com:8443",
                "password": "initial-pool-password"
            }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();

    let raw_initial = db.get_proxy_pool_raw_data("pool-1").await.unwrap().unwrap();
    let sealed_initial = raw_initial["password"].as_str().unwrap().to_owned();
    assert!(sealed_initial.starts_with("rtxe:v1:"));
    assert_ne!(sealed_initial, "initial-pool-password");

    // Partial update omitting password retains exact sealed ciphertext (no double-sealing).
    db.upsert_proxy_pool_with_existing(
        &keys,
        &ProxyPoolInput {
            id: "pool-1".to_owned(),
            is_active: false,
            test_status: Some("retested".to_owned()),
            data: json!({ "proxyUrl": "https://proxy2.example.com:8443" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T01:00:00Z".to_owned(),
        },
        Some(&raw_initial),
    )
    .await
    .unwrap();

    let raw_after = db.get_proxy_pool_raw_data("pool-1").await.unwrap().unwrap();
    assert_eq!(raw_after["password"], sealed_initial);
    assert_eq!(raw_after["proxyUrl"], "https://proxy2.example.com:8443");

    let mut decrypted = raw_after.clone();
    open_sensitive_json_fields(&mut decrypted, &keys, false).unwrap();
    assert_eq!(decrypted["password"], "initial-pool-password");

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn pricing_overrides_cost_calculation_and_candidate_proxy_resolution() {
    let root = unique_dir("p11-pricing-proxy");
    let keys = InMemoryKeyProvider::single(1, [0x55u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();

    // Built-in default pricing calculates exact per-1M token cost and longest prefix wins.
    let mini_cost = db
        .calculate_usage_cost("openai", "gpt-4o-mini", 1_000_000, 500_000, 0)
        .await
        .unwrap();
    assert!((mini_cost - 0.45).abs() < 1e-9);

    let dated_sonnet = db
        .calculate_usage_cost(
            "claude",
            "claude-3-5-sonnet-20241022",
            2_000_000,
            1_000_000,
            0,
        )
        .await
        .unwrap();
    assert!((dated_sonnet - 21.0).abs() < 1e-9);

    // Custom pricing override persists in SQLite kv and takes precedence.
    let mut updates = Map::new();
    updates.insert(
        "openai/gpt-4o-mini".to_owned(),
        json!({ "input": 1.0, "output": 2.0 }),
    );
    db.patch_pricing(&updates).await.unwrap();
    let overridden_cost = db
        .calculate_usage_cost("openai", "gpt-4o-mini", 1_000_000, 1_000_000, 0)
        .await
        .unwrap();
    assert!((overridden_cost - 3.0).abs() < 1e-9);
    assert_eq!(
        db.delete_pricing(Some("openai/gpt-4o-mini")).await.unwrap(),
        1
    );

    // Proxy pool fallback & connection proxy priority + Debug redaction.
    db.upsert_proxy_pool(
        &keys,
        &ProxyPoolInput {
            id: "pool-fallback".to_owned(),
            is_active: true,
            test_status: None,
            data: json!({
                "proxyUrl": "https://pool-proxy.example.com:8443",
                "username": "pool-user",
                "password": "pool-secret-password"
            }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();

    db.upsert_provider_connection(
        &keys,
        &ProviderConnectionInput {
            id: "conn-uses-pool".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Uses Pool".to_owned(),
            email: None,
            priority: 1,
            is_active: true,
            data: json!({ "baseUrl": "https://api.openai.com/v1", "apiKey": "sk-1" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();

    let candidates = db
        .resolve_execution_candidates(&keys, "openai/gpt-4o-mini")
        .await
        .unwrap();
    assert_eq!(candidates.len(), 1);
    let proxy = candidates[0].proxy.as_ref().unwrap();
    assert_eq!(proxy.url, "https://pool-proxy.example.com:8443");
    assert_eq!(proxy.username.as_deref(), Some("pool-user"));
    assert_eq!(proxy.password.as_deref(), Some("pool-secret-password"));
    assert!(!format!("{:?}", candidates[0]).contains("pool-secret-password"));

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn pricing_resolution_parity_cached_tokens_and_patterns() {
    let root = unique_dir("pricing-parity");
    let keys = InMemoryKeyProvider::single(1, [0x56u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();

    // Custom/compatible provider node IDs still match provider-agnostic canonical MODEL_PRICING.
    let compat_gpt4o = db
        .calculate_usage_cost(
            "openai-compatible-chat-abc123",
            "gpt-4o",
            1_000_000,
            500_000,
            0,
        )
        .await
        .unwrap();
    assert!((compat_gpt4o - 7.50).abs() < 1e-9);

    // Vendor-prefixed model IDs strip vendor prefix for canonical lookup.
    // gemini-2.5-pro: input 2.00, output 12.00, cached 0.25.
    // 1M prompt (400k cached -> 600k non-cached) + 500k output:
    // 0.6 * 2.00 + 0.4 * 0.25 + 0.5 * 12.00 = 1.20 + 0.10 + 6.00 = 7.30.
    let gemini_cached = db
        .calculate_usage_cost(
            "openrouter",
            "google/gemini-2.5-pro",
            1_000_000,
            500_000,
            400_000,
        )
        .await
        .unwrap();
    assert!((gemini_cached - 7.30).abs() < 1e-9);

    // Free namespace bills $0 even if the stripped model exists in MODEL_PRICING.
    let free_cost = db
        .calculate_usage_cost(
            "custom-node",
            "cline-free/deepseek-v4.1-flash",
            1_000_000,
            1_000_000,
            0,
        )
        .await
        .unwrap();
    assert!((free_cost - 0.0).abs() < 1e-12);

    // Glob pattern fallback matches unseen model IDs in known families.
    // claude-sonnet-*: input 3.00, output 15.00, cached 0.30.
    let glob_claude = db
        .calculate_usage_cost(
            "anthropic",
            "claude-sonnet-9-preview",
            1_000_000,
            1_000_000,
            0,
        )
        .await
        .unwrap();
    assert!((glob_claude - 18.0).abs() < 1e-9);

    // Provider-specific override (tokenrouter) takes precedence over canonical MODEL_PRICING.
    // tokenrouter "deepseek/deepseek-v3.2": input 0.26, output 0.38, cached 0.13.
    let tr_cost = db
        .calculate_usage_cost(
            "tokenrouter",
            "deepseek/deepseek-v3.2",
            1_000_000,
            1_000_000,
            0,
        )
        .await
        .unwrap();
    assert!((tr_cost - 0.64).abs() < 1e-9);

    // Edge cases: empty model, negative tokens, cached_tokens > prompt_tokens.
    assert_eq!(
        db.calculate_usage_cost("openai", "   ", 1000, 1000, 0)
            .await
            .unwrap(),
        0.0
    );
    assert_eq!(
        db.calculate_usage_cost("openai", "gpt-4o", -500, -100, -50)
            .await
            .unwrap(),
        0.0
    );
    // cached_tokens > prompt_tokens clamps non_cached_input to 0 and cached to prompt_tokens.
    // gpt-4o cached rate = 1.25; 1M prompt, 2M cached -> billed as 1M cached = 1.25.
    let clamped = db
        .calculate_usage_cost("openai", "gpt-4o", 1_000_000, 0, 2_000_000)
        .await
        .unwrap();
    assert!((clamped - 1.25).abs() < 1e-9);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}
