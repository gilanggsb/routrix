use serde_json::Value;
use sqlx::Row;

use crate::shared::{
    db_core::{Database, DbError, ProviderNodeInput, ProviderNodeRecord, helpers::req_str},
    keys::ExternalKeyProvider,
    storage::seal_preserving_sensitive_json_fields,
};

use super::{prefix::rename_model_prefix, repo::validate_outbound_urls_in_json};

impl Database {
    /// Stores a node. Sensitive fields in `data` are sealed with the active
    /// master key; omitted or `"[REDACTED]"` ones keep the stored value.
    pub async fn upsert_provider_node(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        input: &ProviderNodeInput,
    ) -> Result<(), DbError> {
        self.upsert_provider_node_renaming(key_provider, input, None)
            .await
            .map(drop)
    }

    /// Saves the node and moves its saved models from the old prefixes to the
    /// new one in one transaction. `false` means a new model name is taken and
    /// nothing was written.
    pub(crate) async fn upsert_provider_node_renaming(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        input: &ProviderNodeInput,
        rename: Option<(&[&str], &str)>,
    ) -> Result<bool, DbError> {
        if input.id.trim().is_empty()
            || input.node_type.trim().is_empty()
            || input.name.trim().is_empty()
            || !input.data.is_object()
        {
            return Err(DbError::InvalidInput);
        }
        validate_outbound_urls_in_json(&input.data, true)?;
        let existing_raw: Option<String> =
            sqlx::query_scalar("SELECT data FROM providerNodes WHERE id = ?")
                .bind(&input.id)
                .fetch_optional(&self.pool)
                .await?;
        let existing = existing_raw
            .as_deref()
            .and_then(|text| serde_json::from_str::<Value>(text).ok());
        let active_key = key_provider.active_key()?;
        let mut data = input.data.clone();
        seal_preserving_sensitive_json_fields(existing.as_ref(), &mut data, &active_key)?;
        let encoded_data = serde_json::to_string(&data).map_err(|_| DbError::InvalidInput)?;
        let mut tx = self.pool.begin().await?;
        if let Some((old, new)) = rename
            && !rename_model_prefix(&mut tx, old, new).await?
        {
            return Ok(false);
        }
        sqlx::query(
            "INSERT OR REPLACE INTO providerNodes (id, type, name, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&input.id)
        .bind(&input.node_type)
        .bind(&input.name)
        .bind(encoded_data)
        .bind(&input.created_at)
        .bind(&input.updated_at)
        .execute(&mut *tx)
        .await?;
        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(true)
    }

    pub async fn list_provider_nodes(&self) -> Result<Vec<ProviderNodeRecord>, DbError> {
        let rows = sqlx::query(
            "SELECT id, type, name, data, createdAt, updatedAt FROM providerNodes ORDER BY createdAt, id",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut records = Vec::with_capacity(rows.len());
        for row in rows {
            records.push(provider_node_from_row(&row)?);
        }
        Ok(records)
    }

    pub async fn get_provider_node(&self, id: &str) -> Result<Option<ProviderNodeRecord>, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let row = sqlx::query(
            "SELECT id, type, name, data, createdAt, updatedAt FROM providerNodes WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.as_ref().map(provider_node_from_row).transpose()
    }

    pub async fn delete_provider_node(&self, id: &str) -> Result<bool, DbError> {
        self.delete_row_by_id("DELETE FROM providerNodes WHERE id = ?", id)
            .await
    }

    #[cfg(test)]
    pub(crate) async fn insert_raw_provider_node_for_test(
        &self,
        id: &str,
        node_type: &str,
        name: &str,
        data: &Value,
    ) -> Result<(), DbError> {
        let encoded = serde_json::to_string(data).map_err(|_| DbError::InvalidInput)?;
        sqlx::query(
            "INSERT OR REPLACE INTO providerNodes (id, type, name, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, '2026-01-01T00:00:00Z', '2026-01-01T00:00:00Z')",
        )
        .bind(id)
        .bind(node_type)
        .bind(name)
        .bind(encoded)
        .execute(&self.pool)
        .await?;
        Ok(())
    }
}

fn provider_node_from_row(row: &sqlx::sqlite::SqliteRow) -> Result<ProviderNodeRecord, DbError> {
    let raw_data: String = row.get("data");
    let data: Value = serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
    Ok(ProviderNodeRecord {
        id: row.get("id"),
        node_type: row.get("type"),
        name: row.get("name"),
        data,
        created_at: row.get("createdAt"),
        updated_at: row.get("updatedAt"),
    })
}

/// Inserts a node row as given (legacy migration path: the caller seals proxy
/// passwords; other secrets get sealed the next time the node is rewritten).
pub(crate) async fn insert_provider_node_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let data_val = obj.get("data").ok_or(DbError::InvalidInput)?;
    insert_provider_node_row_with_data(tx, obj, data_val).await
}

/// Inserts a node row using `data_val` (already sealed) instead of `obj["data"]`.
pub(crate) async fn insert_provider_node_row_with_data(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    obj: &serde_json::Map<String, Value>,
    data_val: &Value,
) -> Result<(), DbError> {
    validate_outbound_urls_in_json(data_val, true)?;
    let data = serde_json::to_string(data_val).map_err(|_| DbError::InvalidInput)?;
    sqlx::query(
        "INSERT INTO providerNodes (id, type, name, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(req_str(obj, "id")?)
    .bind(req_str(obj, "type")?)
    .bind(req_str(obj, "name")?)
    .bind(data)
    .bind(
        obj.get("createdAt")
            .and_then(Value::as_str)
            .unwrap_or("1970-01-01T00:00:00Z"),
    )
    .bind(
        obj.get("updatedAt")
            .and_then(Value::as_str)
            .unwrap_or("1970-01-01T00:00:00Z"),
    )
    .execute(&mut **tx)
    .await?;
    Ok(())
}
