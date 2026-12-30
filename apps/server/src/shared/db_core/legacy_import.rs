use std::{fs, path::PathBuf};

use serde_json::{Map, Value};

use crate::{
    features::{
        keys::normalize_9router_api_key,
        models::{insert_combo_row, normalize_9router_combo},
        providers::{
            insert_provider_node_row, normalize_9router_connection, normalize_9router_node,
        },
        proxy_pools::{insert_proxy_pool_row, normalize_9router_proxy_pool},
        usage::{
            insert_request_detail_row, insert_usage_daily_row, insert_usage_history_row,
            rebuild_api_key_usage,
        },
    },
    shared::{
        keys::{ExternalKeyProvider, KeyMaterial},
        security::{create_new_private_file, validate_private_path, verify_existing_private_file},
        storage::{seal_plaintext_proxy_passwords, write_backup},
    },
};

use super::{
    Database, DbError, MAX_LEGACY_JSON_BYTES,
    helpers::{is_monitoring_kv_row, read_bounded_private_source, table_row_count},
    legacy_backup::{insert_legacy_api_key, insert_legacy_connection, sanitize_legacy_db_backup},
    migrations::MigrationFailpoint,
};

const LEGACY_FILES: [&str; 4] = [
    "db.json",
    "usage.json",
    "disabledModels.json",
    "request-details.json",
];

impl Database {
    pub async fn import_legacy_json_if_needed(
        &self,
        key_provider: &dyn ExternalKeyProvider,
    ) -> Result<bool, DbError> {
        self.import_legacy_json_inner(key_provider, MigrationFailpoint::None)
            .await
    }

    pub(crate) async fn import_legacy_json_inner(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        failpoint: MigrationFailpoint,
    ) -> Result<bool, DbError> {
        let marker_path = self.data_dir.join("db/.migrated-from-json");
        if verify_existing_private_file(&marker_path)? {
            return Ok(false);
        }
        let present = self.scan_present_legacy_files()?;
        if present.is_empty() {
            return Ok(false);
        }
        for table in ["providerConnections", "apiKeys", "settings"] {
            if table_row_count(&self.pool, table).await? > 0 {
                return Err(DbError::InvalidInput);
            }
        }

        let active_key = key_provider.active_key()?;
        let (parsed_docs, raw_backups) = load_legacy_docs(present, key_provider, &active_key)?;

        let mut tx = self.pool.begin().await?;
        let mut expected_counts = Vec::new();
        if let Some(Value::Object(db_doc)) = parsed_docs.get("db.json") {
            apply_legacy_db_doc(
                &mut tx,
                db_doc,
                key_provider,
                &active_key,
                &mut expected_counts,
            )
            .await?;
        }
        apply_legacy_auxiliary_docs(&mut tx, &parsed_docs, &mut expected_counts).await?;
        rebuild_api_key_usage(&mut tx).await?;
        if failpoint == MigrationFailpoint::LegacyCountMismatch {
            expected_counts.push(("apiKeys", -1));
        }
        for (table, expected) in expected_counts {
            if table_row_count(&mut *tx, table).await? != expected {
                return Err(DbError::InvalidInput);
            }
        }

        tx.commit().await?;
        self.pricing_cache.invalidate();
        for (name, bytes) in raw_backups {
            write_backup(&self.backups_dir.join(format!("legacy-{name}")), &bytes)?;
        }
        create_new_private_file(&marker_path, b"v2\n")?;
        self.enforce_sidecar_modes()?;
        Ok(true)
    }

    fn scan_present_legacy_files(&self) -> Result<Vec<(&'static str, PathBuf)>, DbError> {
        let mut present = Vec::new();
        for name in LEGACY_FILES {
            let path = self.data_dir.join(name);
            validate_private_path(&path)?;
            match fs::symlink_metadata(&path) {
                Ok(meta) => {
                    if meta.file_type().is_symlink() || !meta.is_file() {
                        return Err(DbError::Permission);
                    }
                    if meta.len() > MAX_LEGACY_JSON_BYTES {
                        return Err(DbError::InvalidInput);
                    }
                    present.push((name, path));
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => return Err(DbError::Io),
            }
        }
        Ok(present)
    }
}

/// Parsed legacy documents plus the raw file bytes kept for backup.
type LegacyDocs = (Map<String, Value>, Vec<(&'static str, Vec<u8>)>);

fn load_legacy_docs(
    present: Vec<(&'static str, PathBuf)>,
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
) -> Result<LegacyDocs, DbError> {
    let mut parsed_docs = Map::new();
    let mut raw_backups = Vec::with_capacity(present.len());
    for (name, path) in present {
        let bytes = read_bounded_private_source(&path, MAX_LEGACY_JSON_BYTES)?;
        let doc: Value = serde_json::from_slice(&bytes).map_err(|_| DbError::InvalidInput)?;
        if name == "db.json" {
            if doc
                .get("kv")
                .and_then(Value::as_array)
                .is_some_and(|rows| rows.iter().any(is_monitoring_kv_row))
            {
                return Err(DbError::InvalidInput);
            }
            let sanitized = sanitize_legacy_db_backup(&doc, key_provider, active_key)?;
            let encoded = serde_json::to_vec(&sanitized).map_err(|_| DbError::InvalidInput)?;
            raw_backups.push((name, encoded));
        } else {
            raw_backups.push((name, bytes));
        }
        parsed_docs.insert(name.to_owned(), doc);
    }
    Ok((parsed_docs, raw_backups))
}

async fn apply_legacy_db_doc(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    db_doc: &Map<String, Value>,
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
    expected_counts: &mut Vec<(&'static str, i64)>,
) -> Result<(), DbError> {
    if let Some(settings) = db_doc.get("settings") {
        if !settings.is_object() {
            return Err(DbError::InvalidInput);
        }
        let encoded = serde_json::to_string(settings).map_err(|_| DbError::InvalidInput)?;
        sqlx::query("INSERT INTO settings (id, data) VALUES (1, ?)")
            .bind(encoded)
            .execute(&mut **tx)
            .await?;
        expected_counts.push(("settings", 1));
    }
    apply_legacy_credentials(tx, db_doc, key_provider, active_key, expected_counts).await?;
    for item in legacy_array(db_doc, "providerNodes", expected_counts)? {
        let mut node = normalize_9router_node(item)?;
        seal_plaintext_proxy_passwords(&mut node["data"], active_key)?;
        insert_provider_node_row(tx, &node).await?;
    }
    for item in legacy_array(db_doc, "proxyPools", expected_counts)? {
        let mut pool = normalize_9router_proxy_pool(item)?;
        seal_plaintext_proxy_passwords(&mut pool["data"], active_key)?;
        insert_proxy_pool_row(tx, &pool).await?;
    }
    for item in legacy_array(db_doc, "combos", expected_counts)? {
        insert_combo_row(tx, &normalize_9router_combo(item)?).await?;
    }
    Ok(())
}

async fn apply_legacy_credentials(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    db_doc: &Map<String, Value>,
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
    expected_counts: &mut Vec<(&'static str, i64)>,
) -> Result<(), DbError> {
    for item in legacy_array(db_doc, "providerConnections", expected_counts)? {
        let normalized = normalize_9router_connection(item)?;
        insert_legacy_connection(tx, &normalized, key_provider, active_key).await?;
    }
    for item in legacy_array(db_doc, "apiKeys", expected_counts)? {
        let normalized = normalize_9router_api_key(item)?;
        insert_legacy_api_key(tx, &normalized, key_provider, active_key).await?;
    }
    Ok(())
}

fn legacy_array<'a>(
    db_doc: &'a Map<String, Value>,
    key: &'static str,
    expected_counts: &mut Vec<(&'static str, i64)>,
) -> Result<&'a [Value], DbError> {
    let Some(val) = db_doc.get(key) else {
        return Ok(&[]);
    };
    let items = val.as_array().ok_or(DbError::InvalidInput)?;
    expected_counts.push((key, items.len() as i64));
    Ok(items)
}

async fn apply_legacy_auxiliary_docs(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    parsed_docs: &Map<String, Value>,
    expected_counts: &mut Vec<(&'static str, i64)>,
) -> Result<(), DbError> {
    if let Some(disabled) = parsed_docs.get("disabledModels.json") {
        let encoded = serde_json::to_string(disabled).map_err(|_| DbError::InvalidInput)?;
        sqlx::query(
            "INSERT OR REPLACE INTO kv (scope, key, value) VALUES ('legacy', 'disabledModels', ?)",
        )
        .bind(encoded)
        .execute(&mut **tx)
        .await?;
    }
    if let Some(Value::Object(usage_doc)) = parsed_docs.get("usage.json") {
        if let Some(history) = usage_doc.get("usageHistory") {
            let items = history.as_array().ok_or(DbError::InvalidInput)?;
            for item in items {
                insert_usage_history_row(tx, item).await?;
            }
            expected_counts.push(("usageHistory", items.len() as i64));
        }
        if let Some(daily) = usage_doc.get("usageDaily") {
            let items = daily.as_array().ok_or(DbError::InvalidInput)?;
            for item in items {
                insert_usage_daily_row(tx, item).await?;
            }
            expected_counts.push(("usageDaily", items.len() as i64));
        }
    }
    if let Some(details) = parsed_docs.get("request-details.json") {
        let items = details.as_array().ok_or(DbError::InvalidInput)?;
        for item in items {
            insert_request_detail_row(tx, item).await?;
        }
        expected_counts.push(("requestDetails", items.len() as i64));
    }
    Ok(())
}
