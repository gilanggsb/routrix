use std::borrow::Cow;

use serde_json::{Map, Value};

use crate::{
    features::{
        models::insert_combo_row,
        providers::{
            env_vars::{replace_env_vars, validate_env_var_rows},
            insert_provider_node_row_with_data, validate_outbound_urls_in_json,
        },
        proxy_pools::insert_proxy_pool_row_with_data,
        usage::{
            insert_request_detail_row, insert_usage_daily_row, insert_usage_history_row,
            rebuild_api_key_usage,
        },
    },
    shared::{
        db_core::{
            CHECKPOINT_SCOPE, DELETE_ALL_TABLES, Database, DbError, EXPORT_FORMAT_V1,
            SCHEMA_VERSION,
            helpers::{
                bool_int, gateway_key_hash, is_monitoring_kv_row, opt_str, req_str, require_array,
            },
        },
        keys::{ExternalKeyProvider, KeyMaterial, open_string},
        storage::{open_sensitive_json_fields, seal_sensitive_json_fields},
    },
};

use super::{
    legacy_9router::{is_legacy_9router_payload, normalize_9router_import_payload},
    repo::validate_monitoring_settings_patch,
};

struct ValidatedImport<'a> {
    settings: &'a Map<String, Value>,
    connections: Vec<(&'a Map<String, Value>, Value)>,
    provider_nodes: Vec<(&'a Map<String, Value>, Value)>,
    proxy_pools: Vec<(&'a Map<String, Value>, Value)>,
    /// `None` when the bundle predates the env store; the stored values then stay.
    env_vars: Option<Vec<[String; 4]>>,
    api_keys: Vec<(&'a Map<String, Value>, String)>,
    combos: &'a [Value],
    kv: &'a [Value],
    usage_history: &'a [Value],
    usage_daily: &'a [Value],
    request_details: &'a [Value],
}

impl Database {
    pub async fn import_database(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        payload: &Value,
    ) -> Result<(), DbError> {
        self.import_payload(key_provider, payload, false).await
    }

    /// Imports the plaintext bundle produced by `export_database_portable`
    /// after its passphrase envelope was opened (and so authenticated).
    /// Secrets are re-sealed with this machine's master key.
    pub async fn import_database_portable(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        payload: &Value,
    ) -> Result<(), DbError> {
        self.import_payload(key_provider, payload, true).await
    }

    async fn import_payload(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        payload: &Value,
        trusted_plaintext: bool,
    ) -> Result<(), DbError> {
        let mut tx = self.pool.begin().await?;
        import_payload_in(
            &mut tx,
            key_provider,
            payload,
            trusted_plaintext,
            |_| Ok(()),
        )
        .await?;
        tx.commit().await?;
        self.pricing_cache.invalidate();
        self.enforce_sidecar_modes()?;
        Ok(())
    }
}

pub(crate) async fn import_payload_in<T>(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    key_provider: &dyn ExternalKeyProvider,
    payload: &Value,
    trusted_plaintext: bool,
    policy: impl FnOnce(&Map<String, Value>) -> Result<T, DbError> + Send,
) -> Result<T, DbError> {
    let raw_object = payload.as_object().ok_or(DbError::InvalidInput)?;
    let (normalized_payload, legacy_plaintext) = resolve_import_payload(payload, raw_object)?;
    let allow_legacy_plaintext = legacy_plaintext || trusted_plaintext;
    let object = normalized_payload
        .as_object()
        .ok_or(DbError::InvalidInput)?;
    let validated = validate_import_bundle(object, key_provider, allow_legacy_plaintext)?;
    validate_monitoring_settings_patch(validated.settings)?;

    let policy = policy(validated.settings)?;
    let existing_mitm = load_existing_mitm_sudo(tx).await?;
    for &statement in DELETE_ALL_TABLES {
        sqlx::query(statement).execute(&mut **tx).await?;
    }
    sqlx::query("DELETE FROM kv WHERE scope != ?")
        .bind(CHECKPOINT_SCOPE)
        .execute(&mut **tx)
        .await?;
    insert_settings_preserving_mitm(tx, validated.settings, existing_mitm).await?;
    insert_validated_entities(tx, &validated).await?;
    Ok(policy)
}

fn resolve_import_payload<'a>(
    payload: &'a Value,
    raw_object: &'a Map<String, Value>,
) -> Result<(Cow<'a, Value>, bool), DbError> {
    if raw_object.contains_key("format") || raw_object.contains_key("schemaVersion") {
        let version = raw_object.get("schemaVersion").and_then(Value::as_i64);
        if raw_object.get("format").and_then(Value::as_str) != Some(EXPORT_FORMAT_V1)
            || !matches!(version, Some(v) if (2..=SCHEMA_VERSION).contains(&v))
        {
            return Err(DbError::UnsupportedVersion);
        }
        return Ok((Cow::Borrowed(payload), false));
    }
    if is_legacy_9router_payload(raw_object) {
        return Ok((
            Cow::Owned(normalize_9router_import_payload(raw_object)?),
            true,
        ));
    }
    Err(DbError::UnsupportedVersion)
}

fn validate_import_bundle<'a>(
    object: &'a Map<String, Value>,
    key_provider: &dyn ExternalKeyProvider,
    allow_legacy_plaintext: bool,
) -> Result<ValidatedImport<'a>, DbError> {
    let kv = require_array(object, "kv")?;
    if kv.iter().any(is_monitoring_kv_row) {
        return Err(DbError::InvalidInput);
    }
    let settings = object
        .get("settings")
        .and_then(Value::as_object)
        .ok_or(DbError::InvalidInput)?;
    let raw_connections = require_array(object, "providerConnections")?;
    let provider_nodes = require_array(object, "providerNodes")?;
    let raw_proxy_pools = require_array(object, "proxyPools")?;
    let raw_api_keys = require_array(object, "apiKeys")?;

    let active_key = key_provider.active_key()?;
    let connections = validate_json_secret_rows(
        raw_connections,
        key_provider,
        &active_key,
        allow_legacy_plaintext,
    )?;
    let mut sealed_nodes = Vec::with_capacity(provider_nodes.len());
    for item in provider_nodes {
        let obj = item.as_object().ok_or(DbError::InvalidInput)?;
        let mut data = obj.get("data").cloned().ok_or(DbError::InvalidInput)?;
        validate_outbound_urls_in_json(&data, true)?;
        let _ = open_sensitive_json_fields(&mut data, key_provider, allow_legacy_plaintext)?;
        seal_sensitive_json_fields(&mut data, &active_key)?;
        sealed_nodes.push((obj, data));
    }
    let proxy_pools = validate_json_secret_rows(
        raw_proxy_pools,
        key_provider,
        &active_key,
        allow_legacy_plaintext,
    )?;
    let api_keys = validate_api_key_rows(raw_api_keys, key_provider, allow_legacy_plaintext)?;
    let env_vars = object
        .get("providerEnvVars")
        .map(|_| {
            validate_env_var_rows(
                require_array(object, "providerEnvVars")?,
                key_provider,
                &active_key,
                allow_legacy_plaintext,
            )
        })
        .transpose()?;

    Ok(ValidatedImport {
        settings,
        connections,
        provider_nodes: sealed_nodes,
        proxy_pools,
        env_vars,
        api_keys,
        combos: require_array(object, "combos")?,
        kv,
        usage_history: require_array(object, "usageHistory")?,
        usage_daily: require_array(object, "usageDaily")?,
        request_details: require_array(object, "requestDetails")?,
    })
}

/// Validated import row: source object plus its re-sealed value.
type ValidatedRow<'a, T> = (&'a Map<String, Value>, T);

fn validate_json_secret_rows<'a>(
    items: &'a [Value],
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
    allow_legacy_plaintext: bool,
) -> Result<Vec<ValidatedRow<'a, Value>>, DbError> {
    let mut validated = Vec::with_capacity(items.len());
    for item in items {
        let obj = item.as_object().ok_or(DbError::InvalidInput)?;
        let mut data = obj.get("data").cloned().ok_or(DbError::InvalidInput)?;
        if !data.is_object() {
            return Err(DbError::InvalidInput);
        }
        validate_outbound_urls_in_json(&data, false)?;
        let _ = open_sensitive_json_fields(&mut data, key_provider, allow_legacy_plaintext)?;
        seal_sensitive_json_fields(&mut data, active_key)?;
        validated.push((obj, data));
    }
    Ok(validated)
}

fn validate_api_key_rows<'a>(
    items: &'a [Value],
    key_provider: &dyn ExternalKeyProvider,
    allow_legacy_plaintext: bool,
) -> Result<Vec<ValidatedRow<'a, String>>, DbError> {
    let mut validated = Vec::with_capacity(items.len());
    for item in items {
        let row = item.as_object().ok_or(DbError::InvalidInput)?;
        for field in [
            "dailyTokenLimit",
            "monthlyTokenLimit",
            "lifetimeTokenLimit",
            "rpmLimit",
            "concurrentLimit",
        ] {
            match row.get(field) {
                None | Some(Value::Null) => {}
                Some(value)
                    if value
                        .as_i64()
                        .is_some_and(|n| (1..=9_007_199_254_740_991).contains(&n)) => {}
                _ => return Err(DbError::InvalidInput),
            }
        }
        super::key_policy_io::validate_key_policy(row)?;
        let key_hash = if let Some(hash) = row.get("keyHash") {
            let hash = hash.as_str().ok_or(DbError::InvalidInput)?;
            if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(DbError::InvalidInput);
            }
            hash.to_ascii_lowercase()
        } else {
            // Older exports carry the gateway key itself (sealed or plaintext).
            let stored_key = row
                .get("key")
                .and_then(Value::as_str)
                .ok_or(DbError::InvalidInput)?;
            if stored_key.trim().is_empty() {
                return Err(DbError::InvalidInput);
            }
            let (plaintext, _) = open_string(key_provider, stored_key, allow_legacy_plaintext)?;
            gateway_key_hash(&plaintext)
        };
        validated.push((row, key_hash));
    }
    Ok(validated)
}

async fn load_existing_mitm_sudo(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<Option<Value>, DbError> {
    let existing_raw: Option<String> = sqlx::query_scalar("SELECT data FROM settings WHERE id = 1")
        .fetch_optional(&mut **tx)
        .await?;
    Ok(existing_raw
        .as_deref()
        .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .and_then(|val| {
            val.as_object()
                .and_then(|obj| obj.get("mitmSudoEncrypted").cloned())
        }))
}

async fn insert_settings_preserving_mitm(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    settings_in: &Map<String, Value>,
    existing_mitm: Option<Value>,
) -> Result<(), DbError> {
    let mut new_settings = settings_in.clone();
    new_settings.remove("mitmSudoConfigured");
    new_settings.remove("mitmSudoEncrypted");
    if let Some(mitm_value) = existing_mitm {
        new_settings.insert("mitmSudoEncrypted".to_owned(), mitm_value);
    }
    let encoded =
        serde_json::to_string(&Value::Object(new_settings)).map_err(|_| DbError::InvalidInput)?;
    sqlx::query("INSERT INTO settings (id, data) VALUES (1, ?)")
        .bind(encoded)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn insert_validated_entities(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    validated: &ValidatedImport<'_>,
) -> Result<(), DbError> {
    insert_validated_connections_and_keys(tx, validated).await?;
    if let Some(env_vars) = &validated.env_vars {
        replace_env_vars(tx, env_vars).await?;
    }
    for (obj, sealed_data) in &validated.provider_nodes {
        insert_provider_node_row_with_data(tx, obj, sealed_data).await?;
    }
    for (obj, sealed_data) in &validated.proxy_pools {
        insert_proxy_pool_row_with_data(tx, obj, sealed_data).await?;
    }
    for item in validated.combos {
        insert_combo_row(tx, item).await?;
    }
    for item in validated.kv {
        let obj = item.as_object().ok_or(DbError::InvalidInput)?;
        sqlx::query("INSERT INTO kv (scope, key, value) VALUES (?, ?, ?)")
            .bind(req_str(obj, "scope")?)
            .bind(req_str(obj, "key")?)
            .bind(req_str(obj, "value")?)
            .execute(&mut **tx)
            .await?;
    }
    for item in validated.usage_history {
        insert_usage_history_row(tx, item).await?;
    }
    for item in validated.usage_daily {
        insert_usage_daily_row(tx, item).await?;
    }
    for item in validated.request_details {
        insert_request_detail_row(tx, item).await?;
    }
    rebuild_api_key_usage(tx).await?;
    Ok(())
}

async fn insert_validated_connections_and_keys(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    validated: &ValidatedImport<'_>,
) -> Result<(), DbError> {
    for (conn, sealed_data) in &validated.connections {
        let encoded = serde_json::to_string(sealed_data).map_err(|_| DbError::InvalidInput)?;
        sqlx::query(
            "INSERT INTO providerConnections (id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(req_str(conn, "id")?)
        .bind(req_str(conn, "provider")?)
        .bind(req_str(conn, "authType")?)
        .bind(req_str(conn, "name")?)
        .bind(opt_str(conn, "email")?)
        .bind(conn.get("priority").and_then(Value::as_i64).unwrap_or(0))
        .bind(bool_int(conn, "isActive", true))
        .bind(encoded)
        .bind(req_str(conn, "createdAt")?)
        .bind(req_str(conn, "updatedAt")?)
        .execute(&mut **tx)
        .await?;
    }
    for (row, key_hash) in &validated.api_keys {
        sqlx::query(
            "INSERT INTO apiKeys (id, key, keyHash, name, machineId, isActive, createdAt, accessRestricted, accessAllow, dailyTokenLimit, monthlyTokenLimit, lifetimeTokenLimit, rpmLimit, concurrentLimit, privacyPolicy) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(req_str(row, "id")?)
        .bind(key_hash)
        .bind(key_hash)
        .bind(req_str(row, "name")?)
        .bind(opt_str(row, "machineId")?)
        .bind(bool_int(row, "isActive", true))
        .bind(req_str(row, "createdAt")?)
        .bind(bool_int(row, "accessRestricted", false))
        .bind(opt_str(row, "accessAllow")?)
        .bind(row.get("dailyTokenLimit").and_then(Value::as_i64))
        .bind(row.get("monthlyTokenLimit").and_then(Value::as_i64))
        .bind(row.get("lifetimeTokenLimit").and_then(Value::as_i64))
        .bind(row.get("rpmLimit").and_then(Value::as_i64))
        .bind(row.get("concurrentLimit").and_then(Value::as_i64))
        .bind(super::key_policy_io::key_policy_text(row)?)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}
