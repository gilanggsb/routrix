use serde_json::Value;
use sqlx::Row;

use crate::{
    features::providers::validate_outbound_urls_in_json,
    shared::{
        db_core::{Database, DbError, ProxyEndpointConfig, ProxyPoolInput, ProxyPoolRecord},
        keys::ExternalKeyProvider,
        storage::{
            open_sensitive_json_fields, redact_sensitive_json_fields,
            seal_preserving_sensitive_json_fields,
        },
    },
};

use super::helpers::proxy_endpoint_from_json;

fn proxy_pool_from_row(row: sqlx::sqlite::SqliteRow) -> Result<ProxyPoolRecord, DbError> {
    let raw_data: String = row.get("data");
    let mut data: Value =
        serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
    redact_sensitive_json_fields(&mut data);
    Ok(ProxyPoolRecord {
        id: row.get("id"),
        is_active: row.get::<i64, _>("isActive") != 0,
        test_status: row.get("testStatus"),
        data,
        created_at: row.get("createdAt"),
        updated_at: row.get("updatedAt"),
    })
}

impl Database {
    pub(crate) async fn get_proxy_pool_raw_data(&self, id: &str) -> Result<Option<Value>, DbError> {
        self.get_raw_json_data("SELECT data FROM proxyPools WHERE id = ?", id)
            .await
    }

    pub async fn upsert_proxy_pool(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        input: &ProxyPoolInput,
    ) -> Result<(), DbError> {
        self.upsert_proxy_pool_with_existing(key_provider, input, None)
            .await
    }

    pub(crate) async fn upsert_proxy_pool_with_existing(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        input: &ProxyPoolInput,
        existing_raw: Option<&Value>,
    ) -> Result<(), DbError> {
        if input.id.trim().is_empty() || !input.data.is_object() {
            return Err(DbError::InvalidInput);
        }
        let active_key = key_provider.active_key()?;
        let mut data = input.data.clone();
        seal_preserving_sensitive_json_fields(existing_raw, &mut data, &active_key)?;
        validate_outbound_urls_in_json(&data, false)?;
        let encoded_data = serde_json::to_string(&data).map_err(|_| DbError::InvalidInput)?;
        sqlx::query(
            "INSERT OR REPLACE INTO proxyPools (id, isActive, testStatus, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&input.id)
        .bind(if input.is_active { 1i64 } else { 0i64 })
        .bind(&input.test_status)
        .bind(encoded_data)
        .bind(&input.created_at)
        .bind(&input.updated_at)
        .execute(&self.pool)
        .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn list_proxy_pools(&self) -> Result<Vec<ProxyPoolRecord>, DbError> {
        let rows = sqlx::query(
            "SELECT id, isActive, testStatus, data, createdAt, updatedAt FROM proxyPools ORDER BY createdAt, id",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut pools = Vec::with_capacity(rows.len());
        for row in rows {
            pools.push(proxy_pool_from_row(row)?);
        }
        Ok(pools)
    }

    pub async fn get_proxy_pool(&self, id: &str) -> Result<Option<ProxyPoolRecord>, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let row = sqlx::query(
            "SELECT id, isActive, testStatus, data, createdAt, updatedAt FROM proxyPools WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(proxy_pool_from_row).transpose()
    }

    pub(crate) async fn get_proxy_pool_decrypted(
        &self,
        key_provider: &dyn ExternalKeyProvider,
        id: &str,
        allow_legacy_plaintext: bool,
    ) -> Result<Option<ProxyPoolRecord>, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let row = sqlx::query(
            "SELECT id, isActive, testStatus, data, createdAt, updatedAt FROM proxyPools WHERE id = ?",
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
        Ok(Some(ProxyPoolRecord {
            id: row.get("id"),
            is_active: row.get::<i64, _>("isActive") != 0,
            test_status: row.get("testStatus"),
            data,
            created_at: row.get("createdAt"),
            updated_at: row.get("updatedAt"),
        }))
    }

    pub(crate) async fn update_proxy_pool_test_status(
        &self,
        id: &str,
        test_status: &str,
        updated_at: &str,
    ) -> Result<bool, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let result =
            sqlx::query("UPDATE proxyPools SET testStatus = ?, updatedAt = ? WHERE id = ?")
                .bind(test_status)
                .bind(updated_at)
                .bind(id)
                .execute(&self.pool)
                .await?;
        self.enforce_sidecar_modes()?;
        Ok(result.rows_affected() > 0)
    }

    pub async fn delete_proxy_pool(&self, id: &str) -> Result<bool, DbError> {
        self.delete_row_by_id("DELETE FROM proxyPools WHERE id = ?", id)
            .await
    }

    pub(crate) async fn list_active_proxy_endpoints(
        &self,
        key_provider: &dyn ExternalKeyProvider,
    ) -> Result<Vec<(String, ProxyEndpointConfig)>, DbError> {
        let rows = sqlx::query(
            "SELECT id, data FROM proxyPools WHERE isActive = 1 ORDER BY createdAt ASC, id ASC",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let id: String = row.get("id");
            let raw_data: String = row.get("data");
            let mut data: Value =
                serde_json::from_str(&raw_data).map_err(|_| DbError::UnsupportedVersion)?;
            let _ = open_sensitive_json_fields(&mut data, key_provider, false)?;
            if let Some(cfg) = proxy_endpoint_from_json(&data) {
                out.push((id, cfg));
            }
        }
        Ok(out)
    }
}
