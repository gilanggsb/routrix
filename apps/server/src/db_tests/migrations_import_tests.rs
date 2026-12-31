use std::fs;

use serde_json::json;

use crate::{
    db::{Database, DbError, SCHEMA_VERSION},
    keys::{ExternalKeyProvider, InMemoryKeyProvider, seal_string},
    security::{create_new_private_file, create_private_dir},
    shared::db_core::{DEFAULT_KEY_CONCURRENT_LIMIT, DEFAULT_KEY_RPM_LIMIT, MigrationFailpoint},
};

use super::unique_dir;

#[tokio::test]
async fn fresh_open_migrate_creates_restrictive_modes_and_v2_tables() {
    let root = unique_dir("fresh");
    let db = Database::open(&root).await.unwrap();
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    assert_eq!(db.schema_version().await.unwrap(), SCHEMA_VERSION);

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&root).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(root.join("db")).unwrap().permissions().mode() & 0o777,
            0o700
        );
        assert_eq!(
            fs::metadata(db.db_path()).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }

    let tables: Vec<String> = sqlx::query_scalar(
        "SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'sqlite_%' ORDER BY name",
    )
    .fetch_all(&db.pool)
    .await
    .unwrap();
    assert_eq!(
        tables,
        vec![
            "_meta",
            "apiKeyUsage",
            "apiKeys",
            "combos",
            "kv",
            "privacyFindingsDaily",
            "privacyHeuristicPrefixes",
            "privacyNerPartialDaily",
            "probeRuns",
            "providerConnections",
            "providerEnvVars",
            "providerNodes",
            "proxyPools",
            "requestDetails",
            "settings",
            "usageDaily",
            "usageHistory",
        ]
    );
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn migration_rolls_back_and_creates_pre_schema_backup_from_v1() {
    let root = unique_dir("v1-upgrade");
    let db = Database::open(&root).await.unwrap();
    sqlx::query("CREATE TABLE _meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)")
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO _meta (key, value) VALUES ('schema_version', '1')")
        .execute(&db.pool)
        .await
        .unwrap();

    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    assert!(
        db.migrate_inner(&keys, MigrationFailpoint::BeforeCommit)
            .await
            .is_err()
    );
    assert_eq!(db.schema_version().await.unwrap(), 1);
    assert!(root.join("backups/pre-schema-v1.sqlite").exists());

    db.migrate(&keys).await.unwrap();
    assert_eq!(db.schema_version().await.unwrap(), SCHEMA_VERSION);
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn populated_v2_api_key_and_usage_survive_upgrade_and_reopen() {
    let root = unique_dir("v2-key-limits");
    let keys = InMemoryKeyProvider::single(1, [34u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    for statement in [
        "CREATE TABLE _meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
        "INSERT INTO _meta VALUES ('schema_version', '2')",
        "CREATE TABLE apiKeys (id TEXT PRIMARY KEY, key TEXT NOT NULL UNIQUE, name TEXT NOT NULL, machineId TEXT, isActive INTEGER NOT NULL DEFAULT 1, createdAt TEXT NOT NULL, accessRestricted INTEGER NOT NULL DEFAULT 0, accessAllow TEXT)",
        "CREATE TABLE usageHistory (id INTEGER PRIMARY KEY AUTOINCREMENT, timestamp TEXT NOT NULL, provider TEXT, model TEXT, connectionId TEXT, apiKeyId TEXT, endpoint TEXT, promptTokens INTEGER NOT NULL DEFAULT 0, completionTokens INTEGER NOT NULL DEFAULT 0, cost REAL NOT NULL DEFAULT 0.0, meta TEXT)",
        "INSERT INTO usageHistory (timestamp, apiKeyId, promptTokens, completionTokens) VALUES ('2026-01-01', 'old-key', 7, 4)",
    ] {
        sqlx::query(statement).execute(&db.pool).await.unwrap();
    }
    let sealed = seal_string(&keys.active_key().unwrap(), "fixture-value").unwrap();
    sqlx::query(
        "INSERT INTO apiKeys (id, key, name, machineId, isActive, createdAt, accessRestricted, accessAllow) VALUES ('old-key', ?, 'Old', NULL, 1, '2026-01-01', 0, NULL)",
    )
    .bind(sealed)
    .execute(&db.pool)
    .await
    .unwrap();
    db.migrate(&keys).await.unwrap();
    db.close().await;
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    let metadata = db.get_api_key_metadata("old-key").await.unwrap().unwrap();
    assert_eq!(metadata["name"], "Old");
    for field in ["dailyTokenLimit", "monthlyTokenLimit", "lifetimeTokenLimit"] {
        assert!(metadata.get(field).unwrap().is_null());
    }
    // Pre-v5 key with NULL limits is backfilled with the defaults.
    assert_eq!(metadata["rpmLimit"], DEFAULT_KEY_RPM_LIMIT);
    assert_eq!(metadata["concurrentLimit"], DEFAULT_KEY_CONCURRENT_LIMIT);
    assert!(
        db.resolve_api_key_for_request("fixture-value")
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        db.resolve_api_key_for_request("fixture-valuf")
            .await
            .unwrap()
            .is_none()
    );
    assert!(root.join("backups/pre-schema-v2.sqlite").exists());
    let stored_hash: String =
        sqlx::query_scalar("SELECT keyHash FROM apiKeys WHERE id = 'old-key'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(
        stored_hash,
        crate::shared::db_core::helpers::gateway_key_hash("fixture-value")
    );
    assert_eq!(stored_hash.len(), 64);
    let usage: (i64, i64) = sqlx::query_as(
        "SELECT promptTokens, completionTokens FROM usageHistory WHERE apiKeyId = 'old-key'",
    )
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(usage, (7, 4));
    let agg = db
        .read_api_key_usage("old-key", "2026-01-01")
        .await
        .unwrap();
    assert_eq!(
        (agg.daily_tokens, agg.monthly_tokens, agg.lifetime_tokens),
        (11, 11, 11)
    );
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn migration_upgrades_v2_to_v4_with_cached_tokens_and_v2_import_compat() {
    let root = unique_dir("v2-upgrade");
    let db = Database::open(&root).await.unwrap();
    for stmt in [
        "CREATE TABLE _meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)",
        "CREATE TABLE settings (id INTEGER PRIMARY KEY CHECK (id = 1), data TEXT NOT NULL)",
        "CREATE TABLE providerConnections (id TEXT PRIMARY KEY, provider TEXT NOT NULL, authType TEXT NOT NULL, name TEXT NOT NULL, email TEXT, priority INTEGER NOT NULL DEFAULT 0, isActive INTEGER NOT NULL DEFAULT 1, data TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
        "CREATE TABLE providerNodes (id TEXT PRIMARY KEY, type TEXT NOT NULL, name TEXT NOT NULL, data TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
        "CREATE TABLE proxyPools (id TEXT PRIMARY KEY, isActive INTEGER NOT NULL DEFAULT 1, testStatus TEXT, data TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
        "CREATE TABLE apiKeys (id TEXT PRIMARY KEY, key TEXT NOT NULL UNIQUE, name TEXT NOT NULL, machineId TEXT, isActive INTEGER NOT NULL DEFAULT 1, createdAt TEXT NOT NULL, accessRestricted INTEGER NOT NULL DEFAULT 0, accessAllow TEXT)",
        "CREATE TABLE combos (id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE, kind TEXT NOT NULL DEFAULT 'fallback', models TEXT NOT NULL, createdAt TEXT NOT NULL, updatedAt TEXT NOT NULL)",
        "CREATE TABLE kv (scope TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, PRIMARY KEY (scope, key))",
        "CREATE TABLE usageHistory (id INTEGER PRIMARY KEY AUTOINCREMENT, timestamp TEXT NOT NULL, provider TEXT, model TEXT, connectionId TEXT, apiKeyId TEXT, endpoint TEXT, promptTokens INTEGER NOT NULL DEFAULT 0, completionTokens INTEGER NOT NULL DEFAULT 0, cost REAL NOT NULL DEFAULT 0.0, meta TEXT)",
        "CREATE TABLE usageDaily (dateKey TEXT PRIMARY KEY, data TEXT NOT NULL)",
        "CREATE TABLE requestDetails (id TEXT PRIMARY KEY, timestamp TEXT NOT NULL, provider TEXT, model TEXT, connectionId TEXT, status INTEGER NOT NULL, data TEXT NOT NULL)",
    ] {
        sqlx::query(stmt).execute(&db.pool).await.unwrap();
    }
    sqlx::query("INSERT INTO _meta (key, value) VALUES ('schema_version', '2')")
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO usageHistory (timestamp, provider, model, promptTokens, completionTokens, cost) VALUES ('2026-12-10T00:00:00Z', 'openai', 'gpt-4o', 100, 20, 0.5)")
        .execute(&db.pool)
        .await
        .unwrap();

    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    assert_eq!(db.schema_version().await.unwrap(), SCHEMA_VERSION);
    assert!(root.join("backups/pre-schema-v2.sqlite").exists());
    // Idempotent re-run on current schema.
    db.migrate(&keys).await.unwrap();
    assert_eq!(db.schema_version().await.unwrap(), SCHEMA_VERSION);

    let summary = db.query_usage_summary().await.unwrap();
    assert_eq!(summary.total_requests, 1);
    assert_eq!(summary.total_cached_tokens, 0);
    assert_eq!(summary.history[0].cached_tokens, 0);

    let keys = InMemoryKeyProvider::single(1, [7u8; 32]).unwrap();
    let v2_bundle = json!({
        "format": crate::db::EXPORT_FORMAT_V1,
        "schemaVersion": 2,
        "settings": {},
        "providerConnections": [],
        "providerNodes": [],
        "proxyPools": [],
        "apiKeys": [],
        "combos": [],
        "kv": [],
        "usageHistory": [{
            "timestamp": "2026-12-11T00:00:00Z",
            "provider": "openai",
            "model": "gpt-4o",
            "promptTokens": 50,
            "completionTokens": 10,
            "cost": 0.1
        }],
        "usageDaily": [],
        "requestDetails": []
    });
    db.import_database(&keys, &v2_bundle).await.unwrap();
    let after_v2 = db.query_usage_summary().await.unwrap();
    assert_eq!(after_v2.total_requests, 1);
    assert_eq!(after_v2.total_cached_tokens, 0);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn unsupported_future_schema_fails_closed() {
    let root = unique_dir("future-schema");
    let db = Database::open(&root).await.unwrap();
    sqlx::query("CREATE TABLE _meta (key TEXT PRIMARY KEY, value TEXT NOT NULL)")
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::query("INSERT INTO _meta (key, value) VALUES ('schema_version', '99')")
        .execute(&db.pool)
        .await
        .unwrap();
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    assert_eq!(
        db.migrate(&keys).await.unwrap_err(),
        DbError::UnsupportedVersion
    );
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn checkpoint_backup_legacy_file_import_rejects_scope_before_mutation() {
    let root = unique_dir("legacy-checkpoint-import");
    let db = Database::open(&root).await.unwrap();
    let provider = InMemoryKeyProvider::single(1, [5; 32]).unwrap();
    db.migrate(&provider).await.unwrap();
    let before = db.export_database(&provider).await.unwrap();
    let source = json!({
        "settings": {"theme": "dark"},
        "kv": [{"scope": "monitoring", "key": "checkpoint.v2", "value": "fixture"}]
    });
    create_new_private_file(&root.join("db.json"), &serde_json::to_vec(&source).unwrap()).unwrap();

    let result = db.import_legacy_json_if_needed(&provider).await;
    let after = db.export_database(&provider).await.unwrap();
    let observed = (
        matches!(result, Err(DbError::InvalidInput)),
        before == after,
        fs::read_dir(db.backups_dir()).unwrap().count(),
        root.join("db/.migrated-from-json").exists(),
    );
    assert_eq!(
        observed,
        (true, true, 0, false),
        "invalid input, unchanged DB, no backups, no marker"
    );

    // If settings insertion is reached, this raises a SQL error, not InvalidInput.
    sqlx::query("CREATE TRIGGER forbid_legacy_settings BEFORE INSERT ON settings BEGIN SELECT RAISE(ABORT, 'unexpected mutation'); END")
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(matches!(
        db.import_legacy_json_if_needed(&provider).await,
        Err(DbError::InvalidInput)
    ));
    db.close().await;
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn legacy_json_import_is_atomic_encrypted_and_idempotent() {
    let root = unique_dir("legacy-import");
    create_private_dir(&root).unwrap();
    let legacy_db = json!({
        "settings": {
            "theme": "dark",
            "mitmSudoEncrypted": "legacy-iv:tag:ct",
            "password": "legacy-settings-password",
            "oidcClientSecret": "legacy-oidc-secret"
        },
        "providerConnections": [{
            "id": "conn-1",
            "provider": "openai",
            "authType": "apikey",
            "name": "primary",
            "data": {
                "apiKey": "synthetic-provider-key",
                "nested": {"refreshToken": "synthetic-refresh-token"},
                "token": {"accessToken": "nested-under-sensitive-key"},
                "region": "us"
            }
        }],
        "apiKeys": [{
            "id": "key-1",
            "key": "synthetic-issued-api-key",
            "name": "cli"
        }]
    });
    create_new_private_file(
        &root.join("db.json"),
        serde_json::to_vec(&legacy_db).unwrap().as_slice(),
    )
    .unwrap();

    let keys = InMemoryKeyProvider::single(1, [5u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();

    // Count mismatch rolls back completely without writing marker or legacy backup.
    assert!(
        db.import_legacy_json_inner(&keys, MigrationFailpoint::LegacyCountMismatch)
            .await
            .is_err()
    );
    assert!(!root.join("db/.migrated-from-json").exists());
    assert!(!root.join("backups/legacy-db.json").exists());
    let count_after_fail: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM providerConnections")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(count_after_fail, 0);

    assert!(db.import_legacy_json_if_needed(&keys).await.unwrap());
    assert!(root.join("db/.migrated-from-json").exists());
    assert!(root.join("backups/legacy-db.json").exists());
    let backup_text = fs::read_to_string(root.join("backups/legacy-db.json")).unwrap();
    assert!(!backup_text.contains("synthetic-issued-api-key"));
    assert!(!backup_text.contains("synthetic-provider-key"));
    assert!(!backup_text.contains("synthetic-refresh-token"));
    assert!(!backup_text.contains("nested-under-sensitive-key"));
    assert!(!backup_text.contains("legacy-iv:tag:ct"));
    assert!(!backup_text.contains("legacy-settings-password"));
    assert!(!backup_text.contains("legacy-oidc-secret"));
    let projected_settings = db.get_settings_projected().await.unwrap();
    assert_eq!(projected_settings["mitmSudoConfigured"], true);
    assert!(projected_settings.get("password").is_none());
    assert!(projected_settings.get("oidcClientSecret").is_none());
    let metadata = db.get_api_key_metadata("key-1").await.unwrap().unwrap();
    for field in [
        "dailyTokenLimit",
        "monthlyTokenLimit",
        "lifetimeTokenLimit",
        "rpmLimit",
        "concurrentLimit",
    ] {
        assert!(metadata.get(field).unwrap().is_null());
    }
    // Second call is a no-op.
    assert!(!db.import_legacy_json_if_needed(&keys).await.unwrap());

    let raw_api_key: String = sqlx::query_scalar("SELECT key FROM apiKeys WHERE id = 'key-1'")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert!(!raw_api_key.starts_with("rtxe:v1:"));
    assert!(!raw_api_key.contains("synthetic-issued-api-key"));
    assert!(
        db.resolve_api_key_for_request("synthetic-issued-api-key")
            .await
            .unwrap()
            .is_some()
    );

    let conn = db
        .get_provider_connection_decrypted(&keys, "conn-1", false)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(conn.data["apiKey"], "synthetic-provider-key");
    assert_eq!(
        conn.data["nested"]["refreshToken"],
        "synthetic-refresh-token"
    );
    assert_eq!(conn.data["region"], "us");

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn v5_migration_backfills_only_null_limits_and_runs_once() {
    let root = unique_dir("v5-backfill");
    let db = Database::open(&root).await.unwrap();
    let keys = crate::shared::keys::InMemoryKeyProvider::single(1, [9u8; 32]).unwrap();
    db.migrate(&keys).await.unwrap();
    for (id, rpm, concurrent) in [
        ("k-null", None, None),
        ("k-set", Some(7i64), Some(3i64)),
        ("k-mixed", Some(50), None),
    ] {
        sqlx::query(
            "INSERT INTO apiKeys (id, key, name, createdAt, rpmLimit, concurrentLimit) VALUES (?, ?, ?, '2026-01-01', ?, ?)",
        )
        .bind(id)
        .bind(seal_string(&keys.active_key().unwrap(), &format!("sealed-{id}")).unwrap())
        .bind(id)
        .bind(rpm)
        .bind(concurrent)
        .execute(&db.pool)
        .await
        .unwrap();
    }
    // Pretend the database is still at v4.
    sqlx::query("UPDATE _meta SET value = '4' WHERE key = 'schema_version'")
        .execute(&db.pool)
        .await
        .unwrap();
    db.migrate(&keys).await.unwrap();
    assert_eq!(db.schema_version().await.unwrap(), SCHEMA_VERSION);

    let limits = |id: &'static str| {
        let pool = db.pool.clone();
        async move {
            sqlx::query_as::<_, (Option<i64>, Option<i64>)>(
                "SELECT rpmLimit, concurrentLimit FROM apiKeys WHERE id = ?",
            )
            .bind(id)
            .fetch_one(&pool)
            .await
            .unwrap()
        }
    };
    assert_eq!(limits("k-null").await, (Some(120), Some(10)));
    assert_eq!(limits("k-set").await, (Some(7), Some(3)));
    assert_eq!(limits("k-mixed").await, (Some(50), Some(10)));

    // An explicit null set after the migration stays null on re-run.
    sqlx::query("UPDATE apiKeys SET rpmLimit = NULL, concurrentLimit = NULL WHERE id = 'k-set'")
        .execute(&db.pool)
        .await
        .unwrap();
    db.migrate(&keys).await.unwrap();
    assert_eq!(limits("k-set").await, (None, None));
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn v6_migration_backfills_key_hash_atomically_and_backs_up_first() {
    let root = unique_dir("v6-key-hash");
    let keys = InMemoryKeyProvider::single(1, [8u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    let sealed = seal_string(&keys.active_key().unwrap(), "legacy-gateway-key-value").unwrap();
    sqlx::query("INSERT INTO apiKeys (id, key, name, createdAt) VALUES ('legacy', ?, 'Legacy', '2026-01-01')")
        .bind(sealed)
        .execute(&db.pool)
        .await
        .unwrap();
    // A row that cannot be opened must abort the whole migration.
    sqlx::query("INSERT INTO apiKeys (id, key, name, createdAt) VALUES ('broken', 'not-sealed', 'Broken', '2026-01-01')")
        .execute(&db.pool)
        .await
        .unwrap();
    sqlx::query("UPDATE _meta SET value = '5' WHERE key = 'schema_version'")
        .execute(&db.pool)
        .await
        .unwrap();
    assert!(db.migrate(&keys).await.is_err());
    assert_eq!(db.schema_version().await.unwrap(), 5);
    assert!(root.join("backups/pre-schema-v5.sqlite").exists());
    let hashed: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM apiKeys WHERE keyHash IS NOT NULL")
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(hashed, 0);

    sqlx::query("DELETE FROM apiKeys WHERE id = 'broken'")
        .execute(&db.pool)
        .await
        .unwrap();
    db.migrate(&keys).await.unwrap();
    assert_eq!(db.schema_version().await.unwrap(), SCHEMA_VERSION);
    assert!(
        db.resolve_api_key_for_request("legacy-gateway-key-value")
            .await
            .unwrap()
            .is_some()
    );
    assert!(
        db.resolve_api_key_for_request("legacy-gateway-key-valuf")
            .await
            .unwrap()
            .is_none()
    );
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn v7_migration_replaces_sealed_gateway_keys_with_hash_and_backs_up_first() {
    let root = unique_dir("v7-key-hash-only");
    let keys = InMemoryKeyProvider::single(1, [8u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    let sealed = seal_string(&keys.active_key().unwrap(), "sealed-gateway-key-value").unwrap();
    sqlx::query(
        "INSERT INTO apiKeys (id, key, keyHash, name, createdAt) VALUES ('k', ?, ?, 'K', '2026-01-01')",
    )
    .bind(&sealed)
    .bind(crate::shared::db_core::helpers::gateway_key_hash(
        "sealed-gateway-key-value",
    ))
    .execute(&db.pool)
    .await
    .unwrap();
    sqlx::query("UPDATE _meta SET value = '6' WHERE key = 'schema_version'")
        .execute(&db.pool)
        .await
        .unwrap();
    db.migrate(&keys).await.unwrap();
    assert_eq!(db.schema_version().await.unwrap(), SCHEMA_VERSION);
    assert!(root.join("backups/pre-schema-v6.sqlite").exists());
    let (raw, hash): (String, String) =
        sqlx::query_as("SELECT key, keyHash FROM apiKeys WHERE id = 'k'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(raw, hash);
    assert!(!raw.starts_with("rtxe:"));
    assert!(
        db.resolve_api_key_for_request("sealed-gateway-key-value")
            .await
            .unwrap()
            .is_some()
    );
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

async fn raw_secret_rows(db: &Database) -> Vec<(String, String)> {
    let mut rows = Vec::new();
    for sql in [
        "SELECT data, updatedAt FROM providerConnections ORDER BY id",
        "SELECT data, updatedAt FROM providerNodes ORDER BY id",
        "SELECT data, updatedAt FROM proxyPools ORDER BY id",
    ] {
        rows.extend(
            sqlx::query_as::<_, (String, String)>(sql)
                .fetch_all(&db.pool)
                .await
                .unwrap(),
        );
    }
    rows
}

fn stored_json(raw: &str) -> serde_json::Value {
    serde_json::from_str(raw).unwrap()
}

#[tokio::test]
async fn migration_seals_plaintext_proxy_password() {
    let root = unique_dir("v8-proxy-password");
    let keys = InMemoryKeyProvider::single(1, [8u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    let key = keys.active_key().unwrap();
    let api_key = seal_string(&key, "sk-fixture").unwrap();
    let sealed = seal_string(&key, "sealed-proxy-fixture").unwrap();

    let conn = json!({
        "apiKey": api_key,
        "proxyUrl": "https://proxy.example.test:8443",
        "proxyPassword": "conn-proxy-fixture",
        "providerSpecificData": {"proxy_password": "nested-proxy-fixture"},
        "list": [{"ProxyPassword": "listed-proxy-fixture"}]
    });
    sqlx::query("INSERT INTO providerConnections (id, provider, authType, name, data, createdAt, updatedAt) VALUES ('c', 'openai', 'apikey', 'c', ?, '2026-01-01', '2026-01-02')")
        .bind(conn.to_string())
        .execute(&db.pool)
        .await
        .unwrap();
    db.insert_raw_provider_node_for_test(
        "n",
        "openai-compatible",
        "n",
        &json!({"proxy_password": "node-proxy-fixture", "apiKey": "other-field-fixture"}),
    )
    .await
    .unwrap();
    for (id, data) in [
        (
            "p-empty",
            json!({"proxyUrl": "https://empty.example.test", "proxyPassword": ""}),
        ),
        (
            "p-plain",
            json!({"proxyUrl": "https://proxy.example.test:8443", "proxyPassword": "pool-proxy-fixture"}),
        ),
        (
            "p-sealed",
            json!({"proxyUrl": "https://sealed.example.test", "proxyPassword": sealed}),
        ),
    ] {
        sqlx::query("INSERT INTO proxyPools (id, data, createdAt, updatedAt) VALUES (?, ?, '2026-01-01', '2026-01-02')")
            .bind(id)
            .bind(data.to_string())
            .execute(&db.pool)
            .await
            .unwrap();
    }
    sqlx::query("UPDATE _meta SET value = '7' WHERE key = 'schema_version'")
        .execute(&db.pool)
        .await
        .unwrap();

    let before = raw_secret_rows(&db).await;
    assert!(
        db.migrate_inner(&keys, MigrationFailpoint::BeforeCommit)
            .await
            .is_err()
    );
    assert_eq!(db.schema_version().await.unwrap(), 7);
    assert!(
        raw_secret_rows(&db).await == before,
        "rows changed by a failed migration"
    );

    db.migrate(&keys).await.unwrap();
    assert_eq!(db.schema_version().await.unwrap(), SCHEMA_VERSION);
    assert!(root.join("backups/pre-schema-v7.sqlite").exists());
    let after = raw_secret_rows(&db).await;
    // Order: connection, node, then pools p-empty, p-plain, p-sealed.
    let migrated_conn = stored_json(&after[0].0);
    let node = stored_json(&after[1].0);
    let plain_pool = stored_json(&after[3].0);
    for value in [
        &migrated_conn["proxyPassword"],
        &migrated_conn["providerSpecificData"]["proxy_password"],
        &migrated_conn["list"][0]["ProxyPassword"],
        &node["proxy_password"],
        &plain_pool["proxyPassword"],
    ] {
        assert!(
            value.as_str().unwrap().starts_with("rtxe:v1:"),
            "proxy password not sealed"
        );
    }
    assert!(
        migrated_conn["apiKey"] == conn["apiKey"] && node["apiKey"] == "other-field-fixture",
        "another field changed"
    );
    assert!(after[2] == before[2], "empty proxy password row changed");
    assert!(after[4] == before[4], "sealed proxy password row changed");
    assert!(
        after.iter().zip(&before).all(|(new, old)| new.1 == old.1),
        "updatedAt changed"
    );

    // The gateway reads reject plaintext, so they prove the values open.
    let pools = db.list_active_proxy_endpoints(&keys).await.unwrap();
    let pool = pools.iter().find(|(id, _)| id == "p-plain").unwrap();
    assert!(
        pool.1.password.as_deref() == Some("pool-proxy-fixture"),
        "pool proxy password does not open"
    );
    let connections = db.load_active_connections_decrypted(&keys).await.unwrap();
    assert!(
        connections[0].data["proxyPassword"] == "conn-proxy-fixture"
            && connections[0].data["providerSpecificData"]["proxy_password"]
                == "nested-proxy-fixture",
        "connection proxy password does not open"
    );

    db.migrate(&keys).await.unwrap();
    assert!(
        raw_secret_rows(&db).await == after,
        "second start changed rows"
    );
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn legacy_import_seals_proxy_password() {
    let root = unique_dir("legacy-proxy-password");
    create_private_dir(&root).unwrap();
    let legacy_db = json!({
        "providerNodes": [{
            "id": "node-1",
            "type": "openai-compatible",
            "name": "node",
            "data": {
                "baseUrl": "https://node.example.test/v1",
                "proxyPassword": "node-proxy-fixture"
            }
        }],
        "proxyPools": [{
            "id": "pool-1",
            "data": {
                "proxyUrl": "https://proxy.example.test:8443",
                "proxyPassword": "pool-proxy-fixture"
            }
        }]
    });
    create_new_private_file(
        &root.join("db.json"),
        serde_json::to_vec(&legacy_db).unwrap().as_slice(),
    )
    .unwrap();
    let keys = InMemoryKeyProvider::single(1, [5u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    assert!(db.import_legacy_json_if_needed(&keys).await.unwrap());

    for (raw, _) in raw_secret_rows(&db).await {
        assert!(
            stored_json(&raw)["proxyPassword"]
                .as_str()
                .unwrap()
                .starts_with("rtxe:v1:"),
            "proxy password not sealed"
        );
    }
    let pools = db.list_active_proxy_endpoints(&keys).await.unwrap();
    assert!(
        pools[0].1.password.as_deref() == Some("pool-proxy-fixture"),
        "pool proxy password does not open"
    );
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn import_of_v7_portable_bundle_seals_proxy_password() {
    let root = unique_dir("v7-import-proxy-password");
    let keys = InMemoryKeyProvider::single(1, [6u8; 32]).unwrap();
    let db = Database::open(&root).await.unwrap();
    db.migrate(&keys).await.unwrap();
    let bundle = json!({
        "format": crate::db::EXPORT_FORMAT_V1,
        "schemaVersion": 7,
        "settings": {},
        "providerConnections": [],
        "providerNodes": [],
        "proxyPools": [{
            "id": "pool-1",
            "data": {
                "proxyUrl": "https://proxy.example.test:8443",
                "proxyPassword": "pool-proxy-fixture"
            }
        }],
        "apiKeys": [],
        "combos": [],
        "kv": [],
        "usageHistory": [],
        "usageDaily": [],
        "requestDetails": []
    });
    db.import_database_portable(&keys, &bundle).await.unwrap();
    let rows = raw_secret_rows(&db).await;
    assert!(
        stored_json(&rows[0].0)["proxyPassword"]
            .as_str()
            .unwrap()
            .starts_with("rtxe:v1:"),
        "proxy password not sealed"
    );
    db.close().await;
    let _ = fs::remove_dir_all(&root);
}
