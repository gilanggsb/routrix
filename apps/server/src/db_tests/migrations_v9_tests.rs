use std::fs;

use serde_json::{Value, json};
use sqlx::Row;

use crate::{
    db::{Database, DbError, SCHEMA_VERSION},
    keys::InMemoryKeyProvider,
};

use super::unique_dir;

const KEY_HASH: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

fn bundle(version: i64, api_keys: Vec<Value>) -> Value {
    json!({
        "format": crate::db::EXPORT_FORMAT_V1,
        "schemaVersion": version,
        "settings": {},
        "providerConnections": [],
        "providerNodes": [],
        "proxyPools": [],
        "apiKeys": api_keys,
        "combos": [],
        "kv": [],
        "usageHistory": [],
        "usageDaily": [],
        "requestDetails": []
    })
}

fn key_row(policy: Option<Value>) -> Value {
    let mut row = json!({
        "id": "key-1",
        "keyHash": KEY_HASH,
        "name": "k",
        "isActive": true,
        "createdAt": "2026-01-01T00:00:00Z"
    });
    if let Some(policy) = policy {
        row["privacyPolicy"] = policy;
    }
    row
}

async fn stored_policy(db: &Database) -> Option<String> {
    sqlx::query_scalar("SELECT privacyPolicy FROM apiKeys WHERE id = 'key-1'")
        .fetch_one(&db.pool)
        .await
        .unwrap()
}

async fn table_pk_columns(db: &Database, table: &str) -> Vec<String> {
    let rows = sqlx::query("SELECT name, pk FROM pragma_table_info(?)")
        .bind(table)
        .fetch_all(&db.pool)
        .await
        .unwrap();
    let mut pk: Vec<(i64, String)> = rows
        .iter()
        .filter(|row| row.get::<i64, _>("pk") > 0)
        .map(|row| (row.get("pk"), row.get("name")))
        .collect();
    pk.sort();
    pk.into_iter().map(|(_, name)| name).collect()
}

#[tokio::test]
async fn fresh_database_has_policy_column_and_aggregate_tables() {
    let root = unique_dir("v9-fresh");
    let keys = InMemoryKeyProvider::single(1, [1u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    assert_eq!(db.schema_version().await.unwrap(), SCHEMA_VERSION);
    assert!(SCHEMA_VERSION >= 9);

    sqlx::query("SELECT privacyPolicy FROM apiKeys LIMIT 1")
        .fetch_optional(&db.pool)
        .await
        .unwrap();
    assert_eq!(
        table_pk_columns(&db, "privacyFindingsDaily").await,
        ["day", "apiKeyId", "ruleId", "category", "action"]
    );
    assert_eq!(
        table_pk_columns(&db, "privacyHeuristicPrefixes").await,
        ["prefix"]
    );
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn v8_database_migrates_to_v9_and_keeps_keys_global() {
    let root = unique_dir("v9-upgrade");
    let keys = InMemoryKeyProvider::single(1, [2u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    sqlx::query("INSERT INTO apiKeys (id, key, keyHash, name, isActive, createdAt) VALUES ('key-1', ?, ?, 'k', 1, '2026-01-01')")
        .bind(KEY_HASH)
        .bind(KEY_HASH)
        .execute(&db.pool)
        .await
        .unwrap();
    for statement in [
        "DROP TABLE privacyFindingsDaily",
        "DROP TABLE privacyHeuristicPrefixes",
        "ALTER TABLE apiKeys DROP COLUMN privacyPolicy",
        "UPDATE _meta SET value = '8' WHERE key = 'schema_version'",
    ] {
        sqlx::query(statement).execute(&db.pool).await.unwrap();
    }

    db.migrate(&keys).await.unwrap();
    assert_eq!(db.schema_version().await.unwrap(), SCHEMA_VERSION);
    assert!(root.join("backups/pre-schema-v8.sqlite").exists());
    assert_eq!(stored_policy(&db).await, None);
    assert_eq!(table_pk_columns(&db, "privacyFindingsDaily").await.len(), 5);
    db.migrate(&keys).await.unwrap();
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn per_key_policy_round_trips_through_export_and_import() {
    let root = unique_dir("v9-roundtrip");
    let keys = InMemoryKeyProvider::single(1, [3u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    // Pre-NER bundle: neither person nor address exists in its category map.
    let policy = json!({
        "mode": "redact",
        "categories": {"email": "block"},
        "disabledRules": [],
        "onGuardFailure": "fail_open"
    });
    db.import_database_portable(&keys, &bundle(9, vec![key_row(Some(policy.clone()))]))
        .await
        .unwrap();
    let exported = db.export_database_portable(&keys).await.unwrap();
    assert_eq!(exported["apiKeys"][0]["privacyPolicy"], policy);

    sqlx::query("UPDATE apiKeys SET privacyPolicy = NULL")
        .execute(&db.pool)
        .await
        .unwrap();
    let exported_null = db.export_database_portable(&keys).await.unwrap();
    assert_eq!(exported_null["apiKeys"][0]["privacyPolicy"], Value::Null);

    db.import_database_portable(&keys, &exported).await.unwrap();
    let stored: Value = serde_json::from_str(&stored_policy(&db).await.unwrap()).unwrap();
    assert_eq!(stored, policy);
    let applied = crate::features::privacy::key_override::apply_key_override(
        &crate::features::privacy::policy::PrivacyPolicy::recommended(),
        &stored.to_string(),
    )
    .unwrap();
    use crate::features::privacy::{policy::Action, types::Category};
    assert_eq!(applied.action_for(Category::Person), Some(Action::LogOnly));
    assert_eq!(applied.action_for(Category::Address), Some(Action::LogOnly));
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn older_bundles_import_with_null_policy() {
    let root = unique_dir("v9-old-bundles");
    let keys = InMemoryKeyProvider::single(1, [4u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    for version in 2..=8 {
        db.import_database_portable(&keys, &bundle(version, vec![key_row(None)]))
            .await
            .unwrap();
        assert_eq!(stored_policy(&db).await, None, "v{version}");
    }
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn invalid_per_key_policy_is_rejected_and_nothing_changes() {
    let root = unique_dir("v9-invalid");
    let keys = InMemoryKeyProvider::single(1, [5u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    db.import_database_portable(&keys, &bundle(9, vec![key_row(None)]))
        .await
        .unwrap();

    let bad = [
        json!("redact"),
        json!({"mode": "nope"}),
        json!({"categories": {"nope": "block"}}),
        json!({"categories": {"email": "nope"}}),
        json!({"allowlist": ["x"]}),
        json!({"customRules": []}),
        json!({"mode": "redact", "extra": 1}),
        json!({"onGuardFailure": "maybe"}),
        json!({"ruleActions": {"routrix-known-credential": "log_only"}}),
    ];
    for policy in bad {
        let result = db
            .import_database_portable(&keys, &bundle(9, vec![key_row(Some(policy.clone()))]))
            .await;
        assert!(matches!(result, Err(DbError::InvalidInput)), "{policy}");
    }
    assert_eq!(stored_policy(&db).await, None);

    // Mode may be left out, and an explicit null means global.
    for policy in [json!({"categories": {"email": "redact"}}), Value::Null] {
        db.import_database_portable(&keys, &bundle(9, vec![key_row(Some(policy))]))
            .await
            .unwrap();
    }
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}
