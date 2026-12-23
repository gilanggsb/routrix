//! Per-key privacy policy storage (the `privacyPolicy` column of `apiKeys`).

use serde_json::Value;
use sqlx::Row;

use crate::shared::db_core::{Database, DbError};

/// null = the key follows the global policy.
pub(super) fn privacy_policy_json(row: &sqlx::sqlite::SqliteRow) -> Value {
    row.get::<Option<String>, _>("privacyPolicy")
        .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        .unwrap_or(Value::Null)
}

impl Database {
    /// Sets (`Some(json text)`) or clears (`None`) the per-key privacy override.
    /// `false` means the key does not exist. The caller validates the text first.
    pub async fn set_api_key_privacy_policy(
        &self,
        id: &str,
        policy: Option<&str>,
    ) -> Result<bool, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let result = sqlx::query("UPDATE apiKeys SET privacyPolicy = ? WHERE id = ?")
            .bind(policy)
            .bind(id)
            .execute(&self.pool)
            .await?;
        self.enforce_sidecar_modes()?;
        Ok(result.rows_affected() > 0)
    }
}
