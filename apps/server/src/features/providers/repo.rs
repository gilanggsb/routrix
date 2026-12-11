use serde_json::Value;
use sqlx::Row;

#[cfg(test)]
use crate::shared::storage::seal_sensitive_json_fields;
use crate::shared::{
    db_core::{Database, DbError, ProviderConnectionInput, ProviderConnectionRecord},
    keys::ExternalKeyProvider,
    security::validate_url_literal,
    storage::{
        open_sensitive_json_fields, redact_sensitive_json_fields,
        seal_preserving_sensitive_json_fields,
    },
};

pub const OUTBOUND_URL_KEYS: &[&str] = &[
    "baseUrl",
    "base_url",
    "apiBase",
    "api_base",
    "proxyUrl",
    "proxy_url",
    "url",
    "endpoint",
    "endpointUrl",
    "endpoint_url",
];

/// Recursively collects outbound URL fields from JSON payloads for SSRF validation.
pub fn collect_outbound_url_strings(value: &Value, out: &mut Vec<String>) -> Result<(), DbError> {
    match value {
        Value::Object(map) => {
            let conn_proxy_enabled = map
                .get("connectionProxyEnabled")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            for (key, item) in map {
                collect_map_entry_urls(key, item, conn_proxy_enabled, out)?;
            }
            Ok(())
        }
        Value::Array(items) => {
            for item in items {
                collect_outbound_url_strings(item, out)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn collect_map_entry_urls(
    key: &str,
    item: &Value,
    conn_proxy_enabled: bool,
    out: &mut Vec<String>,
) -> Result<(), DbError> {
    if OUTBOUND_URL_KEYS.contains(&key) {
        match item {
            Value::Null => {}
            Value::String(raw) => out.push(raw.clone()),
            _ => return Err(DbError::InvalidInput),
        }
        return Ok(());
    }
    if key == "connectionProxyUrl" {
        if conn_proxy_enabled {
            match item {
                Value::Null => {}
                Value::String(raw) if !raw.trim().is_empty() => out.push(raw.clone()),
                Value::String(_) => {}
                _ => return Err(DbError::InvalidInput),
            }
        }
        return Ok(());
    }
    collect_outbound_url_strings(item, out)
}

pub(crate) fn validate_outbound_urls_in_json(
    value: &Value,
    require_base_url: bool,
) -> Result<(), DbError> {
    let obj = value.as_object().ok_or(DbError::InvalidInput)?;
    if require_base_url {
        let base_url = obj
            .get("baseUrl")
            .and_then(Value::as_str)
            .ok_or(DbError::InvalidInput)?;
        validate_url_literal(base_url)?;
    }
    let mut urls = Vec::new();
    collect_outbound_url_strings(value, &mut urls)?;
    for url in urls {
        validate_url_literal(&url)?;
    }
    Ok(())
}

fn provider_connection_from_redacted_row(
    row: sqlx::sqlite::SqliteRow,
) -> Result<ProviderConnectionRecord, DbError> {
    let raw_data: String = row.get("data");
    let mut data: Value =
        serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
    redact_sensitive_json_fields(&mut data);
    Ok(ProviderConnectionRecord {
        id: row.get("id"),
        provider: row.get("provider"),
        auth_type: row.get("authType"),
        name: row.get("name"),
        email: row.get("email"),
        priority: row.get("priority"),
        is_active: row.get::<i64, _>("isActive") != 0,
        data,
        created_at: row.get("createdAt"),
        updated_at: row.get("updatedAt"),
    })
}

impl Database {
    pub(crate) async fn get_provider_connection_raw_data(
        &self,
        id: &str,
    ) -> Result<Option<Value>, DbError> {
        self.get_raw_json_data("SELECT data FROM providerConnections WHERE id = ?", id)
            .await
    }

    pub async fn upsert_provider_connection(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        input: &ProviderConnectionInput,
    ) -> Result<(), DbError> {
        self.upsert_provider_connection_with_existing(key_provider, input, None)
            .await
    }

    pub(crate) async fn upsert_provider_connection_with_existing(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        input: &ProviderConnectionInput,
        existing_raw: Option<&Value>,
    ) -> Result<(), DbError> {
        if input.id.trim().is_empty() || input.provider.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let active_key = key_provider.active_key()?;
        let mut data = input.data.clone();
        if !data.is_object() {
            return Err(DbError::InvalidInput);
        }
        seal_preserving_sensitive_json_fields(existing_raw, &mut data, &active_key)?;
        validate_outbound_urls_in_json(&data, false)?;
        let encoded_data = serde_json::to_string(&data).map_err(|_| DbError::InvalidInput)?;
        sqlx::query(
            "INSERT OR REPLACE INTO providerConnections (id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&input.id)
        .bind(&input.provider)
        .bind(&input.auth_type)
        .bind(&input.name)
        .bind(&input.email)
        .bind(input.priority)
        .bind(if input.is_active { 1i64 } else { 0i64 })
        .bind(encoded_data)
        .bind(&input.created_at)
        .bind(&input.updated_at)
        .execute(&self.pool)
        .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn get_provider_connection_decrypted(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        id: &str,
        allow_legacy_plaintext: bool,
    ) -> Result<Option<ProviderConnectionRecord>, DbError> {
        let row = sqlx::query(
            "SELECT id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt FROM providerConnections WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let raw_data: String = row.get("data");
        let mut data: Value =
            serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
        let _ = open_sensitive_json_fields(&mut data, key_provider, allow_legacy_plaintext)?;
        Ok(Some(ProviderConnectionRecord {
            id: row.get("id"),
            provider: row.get("provider"),
            auth_type: row.get("authType"),
            name: row.get("name"),
            email: row.get("email"),
            priority: row.get("priority"),
            is_active: row.get::<i64, _>("isActive") != 0,
            data,
            created_at: row.get("createdAt"),
            updated_at: row.get("updatedAt"),
        }))
    }

    pub async fn list_provider_connections_redacted(
        &self,
    ) -> Result<Vec<ProviderConnectionRecord>, DbError> {
        let rows = sqlx::query(
            "SELECT id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt FROM providerConnections ORDER BY priority, createdAt, id",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut records = Vec::with_capacity(rows.len());
        for row in rows {
            records.push(provider_connection_from_redacted_row(row)?);
        }
        Ok(records)
    }

    pub async fn get_provider_connection_redacted(
        &self,
        id: &str,
    ) -> Result<Option<ProviderConnectionRecord>, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let row = sqlx::query(
            "SELECT id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt FROM providerConnections WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(provider_connection_from_redacted_row).transpose()
    }

    pub async fn delete_provider_connection(&self, id: &str) -> Result<bool, DbError> {
        self.delete_row_by_id("DELETE FROM providerConnections WHERE id = ?", id)
            .await
    }

    #[cfg(test)]
    pub(crate) async fn insert_raw_provider_connection_for_test(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        input: &ProviderConnectionInput,
    ) -> Result<(), DbError> {
        let active_key = key_provider.active_key()?;
        let mut data = input.data.clone();
        seal_sensitive_json_fields(&mut data, &active_key)?;
        let encoded = serde_json::to_string(&data).map_err(|_| DbError::InvalidInput)?;
        sqlx::query(
            "INSERT OR REPLACE INTO providerConnections (id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&input.id)
        .bind(&input.provider)
        .bind(&input.auth_type)
        .bind(&input.name)
        .bind(&input.email)
        .bind(input.priority)
        .bind(if input.is_active { 1i64 } else { 0i64 })
        .bind(encoded)
        .bind(&input.created_at)
        .bind(&input.updated_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}
