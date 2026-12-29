use serde_json::{Value, json};
use sqlx::Row;

use crate::features::providers::env_vars::export_env_vars;
use crate::shared::{
    db_core::{
        CHECKPOINT_SCOPE, Database, DbError, EXPORT_FORMAT_V1, SCHEMA_VERSION,
        helpers::fetch_json_rows, sanitize_request_details_json,
    },
    keys::{ExternalKeyProvider, KeyMaterial},
    storage::{open_sensitive_json_fields, project_settings_json, seal_sensitive_json_fields},
};

impl Database {
    /// Bundle with secrets sealed by this machine's master key (used for local snapshots).
    pub async fn export_database(
        &self,
        key_provider: &dyn ExternalKeyProvider,
    ) -> Result<Value, DbError> {
        self.export_bundle(key_provider, false).await
    }

    /// Bundle with secrets in plaintext, meant to be wrapped by a passphrase
    /// envelope before it leaves the process. Import it with
    /// `import_database_portable`.
    pub async fn export_database_portable(
        &self,
        key_provider: &dyn ExternalKeyProvider,
    ) -> Result<Value, DbError> {
        self.export_bundle(key_provider, true).await
    }

    async fn export_bundle(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        portable: bool,
    ) -> Result<Value, DbError> {
        let active_key = key_provider.active_key()?;
        let mut tx = self.pool.begin().await?;

        let settings = get_settings_projected_tx(&mut tx).await?;
        let connections = export_connections(&mut tx, key_provider, &active_key, portable).await?;
        let env_vars = export_env_vars(&mut tx, key_provider, &active_key, portable).await?;
        let api_keys = export_api_keys(&mut tx).await?;
        let provider_nodes =
            export_provider_nodes(&mut tx, key_provider, &active_key, portable).await?;
        let proxy_pools = export_proxy_pools(&mut tx, key_provider, &active_key, portable).await?;
        let combos = export_combos(&mut tx).await?;
        let kv = export_kv(&mut tx).await?;
        let usage_history = export_usage_history(&mut tx).await?;
        let usage_daily = export_usage_daily(&mut tx).await?;
        let request_details = export_request_details(&mut tx).await?;

        tx.commit().await?;

        Ok(json!({
            "format": EXPORT_FORMAT_V1,
            "schemaVersion": SCHEMA_VERSION,
            "settings": settings,
            "providerConnections": connections,
            "providerNodes": provider_nodes,
            "providerEnvVars": env_vars,
            "proxyPools": proxy_pools,
            "apiKeys": api_keys,
            "combos": combos,
            "kv": kv,
            "usageHistory": usage_history,
            "usageDaily": usage_daily,
            "requestDetails": request_details,
        }))
    }
}

async fn get_settings_projected_tx(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<Value, DbError> {
    let raw: Option<String> = sqlx::query_scalar("SELECT data FROM settings WHERE id = 1")
        .fetch_optional(&mut **tx)
        .await?;
    Ok(project_settings_json(raw.as_deref())?)
}

async fn export_connections(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
    portable: bool,
) -> Result<Vec<Value>, DbError> {
    fetch_json_rows(
        tx,
        "SELECT id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt FROM providerConnections ORDER BY id",
        |row| {
            let raw_data: String = row.get("data");
            let mut data: Value =
                serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
            let _ = open_sensitive_json_fields(&mut data, key_provider, true)?;
            if !portable {
                seal_sensitive_json_fields(&mut data, active_key)?;
            }
            Ok(json!({
                "id": row.get::<String, _>("id"),
                "provider": row.get::<String, _>("provider"),
                "authType": row.get::<String, _>("authType"),
                "name": row.get::<String, _>("name"),
                "email": row.get::<Option<String>, _>("email"),
                "priority": row.get::<i64, _>("priority"),
                "isActive": row.get::<i64, _>("isActive") != 0,
                "data": data,
                "createdAt": row.get::<String, _>("createdAt"),
                "updatedAt": row.get::<String, _>("updatedAt"),
            }))
        },
    )
    .await
}

async fn export_api_keys(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<Vec<Value>, DbError> {
    fetch_json_rows(
        tx,
        "SELECT id, keyHash, name, machineId, isActive, createdAt, accessRestricted, accessAllow, dailyTokenLimit, monthlyTokenLimit, lifetimeTokenLimit, rpmLimit, concurrentLimit, privacyPolicy FROM apiKeys ORDER BY id",
        |row| {
            Ok(json!({
                "id": row.get::<String, _>("id"),
                "keyHash": row.get::<String, _>("keyHash"),
                "name": row.get::<String, _>("name"),
                "machineId": row.get::<Option<String>, _>("machineId"),
                "isActive": row.get::<i64, _>("isActive") != 0,
                "createdAt": row.get::<String, _>("createdAt"),
                "accessRestricted": row.get::<i64, _>("accessRestricted") != 0,
                "accessAllow": row.get::<Option<String>, _>("accessAllow"),
                "dailyTokenLimit": row.get::<Option<i64>, _>("dailyTokenLimit"),
                "monthlyTokenLimit": row.get::<Option<i64>, _>("monthlyTokenLimit"),
                "lifetimeTokenLimit": row.get::<Option<i64>, _>("lifetimeTokenLimit"),
                "rpmLimit": row.get::<Option<i64>, _>("rpmLimit"),
                "concurrentLimit": row.get::<Option<i64>, _>("concurrentLimit"),
                "privacyPolicy": super::key_policy_io::key_policy_value(row.get("privacyPolicy")),
            }))
        },
    )
    .await
}

async fn export_provider_nodes(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
    portable: bool,
) -> Result<Vec<Value>, DbError> {
    fetch_json_rows(
        tx,
        "SELECT id, type, name, data, createdAt, updatedAt FROM providerNodes ORDER BY id",
        |row| {
            let data_str: String = row.get("data");
            let mut data: Value =
                serde_json::from_str(&data_str).map_err(|_| DbError::UnsupportedVersion)?;
            let _ = open_sensitive_json_fields(&mut data, key_provider, true)?;
            if !portable {
                seal_sensitive_json_fields(&mut data, active_key)?;
            }
            Ok(json!({
                "id": row.get::<String, _>("id"),
                "type": row.get::<String, _>("type"),
                "name": row.get::<String, _>("name"),
                "data": data,
                "createdAt": row.get::<String, _>("createdAt"),
                "updatedAt": row.get::<String, _>("updatedAt"),
            }))
        },
    )
    .await
}

async fn export_proxy_pools(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
    portable: bool,
) -> Result<Vec<Value>, DbError> {
    fetch_json_rows(
        tx,
        "SELECT id, isActive, testStatus, data, createdAt, updatedAt FROM proxyPools ORDER BY id",
        |row| {
            let data_str: String = row.get("data");
            let mut data: Value =
                serde_json::from_str(&data_str).map_err(|_| DbError::UnsupportedVersion)?;
            let _ = open_sensitive_json_fields(&mut data, key_provider, true)?;
            if !portable {
                seal_sensitive_json_fields(&mut data, active_key)?;
            }
            Ok(json!({
                "id": row.get::<String, _>("id"),
                "isActive": row.get::<i64, _>("isActive") != 0,
                "testStatus": row.get::<Option<String>, _>("testStatus"),
                "data": data,
                "createdAt": row.get::<String, _>("createdAt"),
                "updatedAt": row.get::<String, _>("updatedAt"),
            }))
        },
    )
    .await
}

async fn export_combos(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<Vec<Value>, DbError> {
    fetch_json_rows(
        tx,
        "SELECT id, name, kind, models, createdAt, updatedAt FROM combos ORDER BY id",
        |row| {
            let models_str: String = row.get("models");
            let models: Value =
                serde_json::from_str(&models_str).map_err(|_| DbError::UnsupportedVersion)?;
            Ok(json!({
                "id": row.get::<String, _>("id"),
                "name": row.get::<String, _>("name"),
                "kind": row.get::<String, _>("kind"),
                "models": models,
                "createdAt": row.get::<String, _>("createdAt"),
                "updatedAt": row.get::<String, _>("updatedAt"),
            }))
        },
    )
    .await
}

async fn export_kv(tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>) -> Result<Vec<Value>, DbError> {
    let rows = sqlx::query(
        "SELECT scope, key, value FROM kv WHERE scope NOT IN ('pricing_catalog', ?) ORDER BY scope, key",
    )
    .bind(CHECKPOINT_SCOPE)
    .fetch_all(&mut **tx)
    .await?;
    Ok(rows
        .into_iter()
        .map(|row| {
            json!({
                "scope": row.get::<String, _>("scope"),
                "key": row.get::<String, _>("key"),
                "value": row.get::<String, _>("value"),
            })
        })
        .collect())
}

async fn export_usage_history(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<Vec<Value>, DbError> {
    fetch_json_rows(
        tx,
        "SELECT id, timestamp, provider, model, connectionId, apiKeyId, endpoint, promptTokens, completionTokens, cachedTokens, cost, meta FROM usageHistory ORDER BY id",
        |row| {
            Ok(json!({
                "id": row.get::<i64, _>("id"),
                "timestamp": row.get::<String, _>("timestamp"),
                "provider": row.get::<Option<String>, _>("provider"),
                "model": row.get::<Option<String>, _>("model"),
                "connectionId": row.get::<Option<String>, _>("connectionId"),
                "apiKeyId": row.get::<Option<String>, _>("apiKeyId"),
                "endpoint": row.get::<Option<String>, _>("endpoint"),
                "promptTokens": row.get::<i64, _>("promptTokens"),
                "completionTokens": row.get::<i64, _>("completionTokens"),
                "cachedTokens": row.get::<i64, _>("cachedTokens"),
                "cost": row.get::<f64, _>("cost"),
                "meta": row.get::<Option<String>, _>("meta"),
            }))
        },
    )
    .await
}

async fn export_usage_daily(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<Vec<Value>, DbError> {
    fetch_json_rows(
        tx,
        "SELECT dateKey, data FROM usageDaily ORDER BY dateKey",
        |row| {
            let data_str: String = row.get("data");
            let data: Value =
                serde_json::from_str(&data_str).map_err(|_| DbError::UnsupportedVersion)?;
            Ok(json!({
                "dateKey": row.get::<String, _>("dateKey"),
                "data": data,
            }))
        },
    )
    .await
}

async fn export_request_details(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
) -> Result<Vec<Value>, DbError> {
    fetch_json_rows(
        tx,
        "SELECT id, timestamp, provider, model, connectionId, status, data FROM requestDetails ORDER BY id",
        |row| {
            let data_str: String = row.get("data");
            let mut data: Value =
                serde_json::from_str(&data_str).map_err(|_| DbError::UnsupportedVersion)?;
            sanitize_request_details_json(&mut data);
            Ok(json!({
                "id": row.get::<String, _>("id"),
                "timestamp": row.get::<String, _>("timestamp"),
                "provider": row.get::<Option<String>, _>("provider"),
                "model": row.get::<Option<String>, _>("model"),
                "connectionId": row.get::<Option<String>, _>("connectionId"),
                "status": row.get::<i64, _>("status"),
                "data": data,
            }))
        },
    )
    .await
}
