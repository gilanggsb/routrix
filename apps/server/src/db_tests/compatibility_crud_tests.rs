use std::fs;

use serde_json::json;

use crate::{
    db::{
        ComboInput, Database, ProviderConnectionInput, ProviderNodeInput, ProxyPoolInput,
        UsageRecordInput,
    },
    keys::InMemoryKeyProvider,
};

use super::unique_dir;

#[tokio::test]
async fn compatibility_crud_redaction_and_delete_roundtrip() {
    let root = unique_dir("p5-crud-roundtrip");
    let db = Database::open(&root).await.unwrap();
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    let keys = InMemoryKeyProvider::single(1, [0x44u8; 32]).unwrap();

    db.set_alias("fast", "openai/gpt-4o-mini").await.unwrap();
    assert_eq!(
        db.list_aliases().await.unwrap(),
        vec![("fast".to_owned(), "openai/gpt-4o-mini".to_owned())]
    );
    assert!(db.delete_alias("fast").await.unwrap());
    assert!(!db.delete_alias("fast").await.unwrap());

    db.upsert_provider_connection(
        &keys,
        &ProviderConnectionInput {
            id: "conn-1".to_owned(),
            provider: "openai".to_owned(),
            auth_type: "apikey".to_owned(),
            name: "Primary OpenAI".to_owned(),
            email: None,
            priority: 1,
            is_active: true,
            data: json!({
                "apiKey": "sk-super-secret-provider",
                "accessToken": "tok-super-secret",
                "baseUrl": "https://api.openai.com/v1"
            }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    let listed_conns = db.list_provider_connections_redacted().await.unwrap();
    assert_eq!(listed_conns.len(), 1);
    assert_eq!(listed_conns[0].data["apiKey"], "[REDACTED]");
    assert_eq!(listed_conns[0].data["accessToken"], "[REDACTED]");
    assert_eq!(listed_conns[0].data["baseUrl"], "https://api.openai.com/v1");
    let got_conn = db
        .get_provider_connection_redacted("conn-1")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(got_conn.data["apiKey"], "[REDACTED]");
    assert!(db.delete_provider_connection("conn-1").await.unwrap());
    assert!(
        db.get_provider_connection_redacted("conn-1")
            .await
            .unwrap()
            .is_none()
    );

    db.upsert_provider_node(
        &keys,
        &ProviderNodeInput {
            id: "node-1".to_owned(),
            node_type: "openai-compatible".to_owned(),
            name: "Custom Node".to_owned(),
            data: json!({ "baseUrl": "https://api.example.com/v1" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    assert!(db.delete_provider_node("node-1").await.unwrap());
    assert!(db.get_provider_node("node-1").await.unwrap().is_none());

    db.upsert_combo(&ComboInput {
        id: "combo-1".to_owned(),
        name: "smart".to_owned(),
        kind: "fallback".to_owned(),
        models: json!(["openai/gpt-4o"]),
        created_at: "2026-12-10T00:00:00Z".to_owned(),
        updated_at: "2026-12-10T00:00:00Z".to_owned(),
    })
    .await
    .unwrap();
    assert_eq!(
        db.get_combo("combo-1").await.unwrap().unwrap().name,
        "smart"
    );
    assert!(db.delete_combo("combo-1").await.unwrap());
    assert!(db.get_combo("combo-1").await.unwrap().is_none());

    db.upsert_proxy_pool(
        &keys,
        &ProxyPoolInput {
            id: "pool-1".to_owned(),
            is_active: true,
            test_status: Some("ok".to_owned()),
            data: json!({ "proxyUrl": "https://proxy.example.com:8443", "password": "pool-secret" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    let raw_pool = db.get_proxy_pool_raw_data("pool-1").await.unwrap().unwrap();
    assert!(
        raw_pool["password"]
            .as_str()
            .unwrap()
            .starts_with("rtxe:v1:")
    );
    assert_ne!(raw_pool["password"], "pool-secret");
    let pools = db.list_proxy_pools().await.unwrap();
    assert_eq!(pools.len(), 1);
    assert_eq!(pools[0].data["password"], "[REDACTED]");
    assert_eq!(
        db.get_proxy_pool("pool-1").await.unwrap().unwrap().id,
        "pool-1"
    );
    assert!(db.delete_proxy_pool("pool-1").await.unwrap());
    assert!(db.get_proxy_pool("pool-1").await.unwrap().is_none());

    db.insert_api_key(
        &keys,
        "k-1",
        "sk-raw-api-key",
        "Main",
        "2026-12-10T00:00:00Z",
    )
    .await
    .unwrap();
    assert_eq!(
        db.get_api_key_metadata("k-1").await.unwrap().unwrap()["name"],
        "Main"
    );
    let updated = db
        .update_api_key_metadata(
            "k-1",
            Some("Renamed"),
            Some(false),
            Some(true),
            Some(Some("gpt-*")),
            [None; 5],
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(updated["name"], "Renamed");
    assert_eq!(updated["isActive"], false);
    assert!(db.delete_api_key("k-1").await.unwrap());
    assert!(db.get_api_key_metadata("k-1").await.unwrap().is_none());

    db.record_usage_and_detail(&UsageRecordInput {
        timestamp: "2026-12-10T02:00:00Z".to_owned(),
        date_key: "2026-12-10".to_owned(),
        provider: Some("openai".to_owned()),
        model: Some("gpt-4o".to_owned()),
        connection_id: Some("conn-1".to_owned()),
        api_key_id: Some("k-1".to_owned()),
        endpoint: Some("/v1/chat/completions".to_owned()),
        prompt_tokens: 5,
        completion_tokens: 5,
        cached_tokens: 0,
        cost: 0.01,
        meta: None,
        detail_id: "det-red".to_owned(),
        status: 200,
        detail_data: json!({
            "request": { "headers": { "authorization": "Bearer top-secret" } }
        }),
    })
    .await
    .unwrap();
    let details = db.list_request_details_sanitized(10).await.unwrap();
    assert_eq!(details.len(), 1);
    assert_eq!(
        details[0].data["request"]["headers"]["authorization"],
        "[REDACTED]"
    );

    // Verify export_database seals proxyPools credentials and sanitizes raw requestDetails rows.
    db.upsert_proxy_pool(
        &keys,
        &ProxyPoolInput {
            id: "pool-export".to_owned(),
            is_active: true,
            test_status: None,
            data: json!({ "proxyUrl": "https://proxy.example.com:8443", "password": "pool-export-secret" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO requestDetails (id, timestamp, provider, model, connectionId, status, data) VALUES ('det-raw-sql', '2026-12-10T03:00:00Z', 'openai', 'gpt-4o', 'c1', 200, ?)",
    )
    .bind(r#"{"request":{"headers":{"authorization":"Bearer raw-sql-secret"}}}"#)
    .execute(&db.pool)
    .await
    .unwrap();
    let exported = db.export_database(&keys).await.unwrap();
    let export_str = serde_json::to_string(&exported).unwrap();
    assert!(!export_str.contains("pool-export-secret"));
    assert!(!export_str.contains("raw-sql-secret"));
    assert!(export_str.contains("rtxe:v1:"));
    db.import_database(&keys, &exported).await.unwrap();

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn provider_node_secrets_are_sealed_legacy_rows_resealed_and_rotated() {
    let root = unique_dir("t6-node-secrets");
    let db = Database::open(&root).await.unwrap();
    let mut keys = InMemoryKeyProvider::single(1, [0x31u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();

    // A legacy row with a raw secret stays readable.
    db.insert_raw_provider_node_for_test(
        "legacy",
        "openai-compatible",
        "Legacy",
        &json!({ "baseUrl": "https://api.example.com/v1", "apiKey": "sk-legacy-node" }),
    )
    .await
    .unwrap();
    let legacy = db.get_provider_node("legacy").await.unwrap().unwrap();
    assert_eq!(legacy.data["apiKey"], "sk-legacy-node");

    // Rewriting it (secret omitted) seals the stored secret.
    db.upsert_provider_node(
        &keys,
        &ProviderNodeInput {
            id: "legacy".to_owned(),
            node_type: "openai-compatible".to_owned(),
            name: "Legacy".to_owned(),
            data: json!({ "baseUrl": "https://api.example.com/v1" }),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        },
    )
    .await
    .unwrap();
    let sealed = db.get_provider_node("legacy").await.unwrap().unwrap();
    let sealed_key = sealed.data["apiKey"].as_str().unwrap();
    assert!(sealed_key.starts_with("rtxe:v1:00000001:"));

    // Rotation re-seals nodes with the new key version.
    keys.add_version(2, [0x32u8; 32], true).unwrap();
    assert_eq!(db.rotate_encryption_key(&keys, 2, false).await.unwrap(), 1);
    let rotated = db.get_provider_node("legacy").await.unwrap().unwrap();
    assert!(
        rotated.data["apiKey"]
            .as_str()
            .unwrap()
            .starts_with("rtxe:v1:00000002:")
    );
    let exported = db.export_database(&keys).await.unwrap().to_string();
    assert!(!exported.contains("sk-legacy-node"));

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

async fn open_test_db(label: &str) -> (std::path::PathBuf, Database) {
    let root = unique_dir(label);
    let db = Database::open(&root).await.unwrap();
    let keys = InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    (root, db)
}

#[tokio::test]
async fn bulk_delete_aliases_is_atomic_and_cleans_meta() {
    let (root, db) = open_test_db("bulk-del-meta").await;
    for alias in ["openai/a", "openai/b", "openai/c"] {
        db.set_alias(alias, alias).await.unwrap();
    }
    db.set_model_capabilities("openai/a", &["chat"])
        .await
        .unwrap();
    db.set_model_capabilities("openai/b", &["chat", "vision"])
        .await
        .unwrap();
    db.set_model_capabilities("unrelated/model", &["chat"])
        .await
        .unwrap();

    let result = db
        .delete_aliases_bulk(
            &[
                "openai/a".to_owned(),
                "openai/b".to_owned(),
                "openai/a".to_owned(),
                "openai/missing".to_owned(),
            ],
            false,
            "2026-12-31T02:00:00Z",
        )
        .await
        .unwrap();
    assert_eq!(result.deleted, vec!["openai/a", "openai/b"]);
    assert_eq!(result.not_found, vec!["openai/missing"]);
    assert!(result.removed_aliases.is_empty());
    assert!(result.updated_combos.is_empty());

    assert_eq!(
        db.list_aliases().await.unwrap(),
        vec![("openai/c".to_owned(), "openai/c".to_owned())]
    );
    let meta_keys: Vec<String> =
        sqlx::query_scalar("SELECT key FROM kv WHERE scope = 'model_meta' ORDER BY key")
            .fetch_all(&db.pool)
            .await
            .unwrap();
    assert_eq!(meta_keys, vec!["unrelated/model"]);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn bulk_delete_aliases_cleanup_references_handles_chains_and_combos() {
    let (root, db) = open_test_db("bulk-del-refs").await;
    db.set_alias("openrouter/openai/gpt-4.1", "openrouter/openai/gpt-4.1")
        .await
        .unwrap();
    db.set_alias("primary-gpt", "openrouter/openai/gpt-4.1")
        .await
        .unwrap();
    db.set_alias("fast-coder", "primary-gpt").await.unwrap();
    db.set_alias("keep-me", "other/model").await.unwrap();
    // Circular chain must terminate safely without deleting unrelated aliases.
    db.set_alias("cycle-a", "cycle-b").await.unwrap();
    db.set_alias("cycle-b", "cycle-a").await.unwrap();
    db.set_model_capabilities("primary-gpt", &["chat"])
        .await
        .unwrap();

    db.upsert_combo(&ComboInput {
        id: "combo-mixed".to_owned(),
        name: "mixed".to_owned(),
        kind: "fallback".to_owned(),
        models: json!([
            "openrouter/openai/gpt-4.1",
            { "model": "fast-coder", "weight": 2 },
            "other/model"
        ]),
        created_at: "2026-12-30T00:00:00Z".to_owned(),
        updated_at: "2026-12-30T00:00:00Z".to_owned(),
    })
    .await
    .unwrap();
    db.upsert_combo(&ComboInput {
        id: "combo-empty".to_owned(),
        name: "only-removed".to_owned(),
        kind: "fallback".to_owned(),
        models: json!(["primary-gpt"]),
        created_at: "2026-12-30T00:00:00Z".to_owned(),
        updated_at: "2026-12-30T00:00:00Z".to_owned(),
    })
    .await
    .unwrap();

    let result = db
        .delete_aliases_bulk(
            &["openrouter/openai/gpt-4.1".to_owned()],
            true,
            "2026-12-31T02:00:00Z",
        )
        .await
        .unwrap();
    assert_eq!(result.deleted, vec!["openrouter/openai/gpt-4.1"]);
    assert_eq!(result.removed_aliases, vec!["primary-gpt", "fast-coder"]);
    assert_eq!(result.updated_combos, vec!["only-removed", "mixed"]);

    let remaining_aliases: Vec<String> = db
        .list_aliases()
        .await
        .unwrap()
        .into_iter()
        .map(|(k, _)| k)
        .collect();
    assert_eq!(remaining_aliases, vec!["cycle-a", "cycle-b", "keep-me"]);

    let mixed = db.get_combo("combo-mixed").await.unwrap().unwrap();
    assert_eq!(mixed.models, json!(["other/model"]));
    assert_eq!(mixed.updated_at, "2026-12-31T02:00:00Z");

    let emptied = db.get_combo("combo-empty").await.unwrap().unwrap();
    assert_eq!(emptied.models, json!([]));

    let meta_keys: Vec<String> =
        sqlx::query_scalar("SELECT key FROM kv WHERE scope = 'model_meta' ORDER BY key")
            .fetch_all(&db.pool)
            .await
            .unwrap();
    assert!(meta_keys.is_empty());

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn bulk_delete_aliases_rejects_invalid_input() {
    let (root, db) = open_test_db("bulk-del-invalid").await;
    db.set_alias("openai/keep", "openai/keep").await.unwrap();

    assert!(
        db.delete_aliases_bulk(&[], false, "2026-12-31T02:00:00Z")
            .await
            .is_err()
    );
    assert!(
        db.delete_aliases_bulk(&["   ".to_owned()], false, "2026-12-31T02:00:00Z")
            .await
            .is_err()
    );
    let too_many: Vec<String> = (0..501).map(|i| format!("m/{i}")).collect();
    assert!(
        db.delete_aliases_bulk(&too_many, false, "2026-12-31T02:00:00Z")
            .await
            .is_err()
    );
    assert_eq!(
        db.list_aliases().await.unwrap(),
        vec![("openai/keep".to_owned(), "openai/keep".to_owned())]
    );

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}
