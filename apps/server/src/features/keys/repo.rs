use serde_json::{Value, json};
use sqlx::Row;

use crate::shared::{
    db_core::{
        ApiKeyAccessRecord, ApiKeyInput, ApiKeyUsage, DEFAULT_KEY_CONCURRENT_LIMIT,
        DEFAULT_KEY_RPM_LIMIT, Database, DbError,
        helpers::{bool_int, gateway_key_hash, req_str},
    },
    keys::ExternalKeyProvider,
};

fn api_key_metadata_from_row(row: &sqlx::sqlite::SqliteRow) -> Value {
    json!({
        "id": row.get::<String, _>("id"),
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
        // null = the key follows the global policy.
        "privacyPolicy": row
            .get::<Option<String>, _>("privacyPolicy")
            .and_then(|raw| serde_json::from_str::<Value>(&raw).ok()),
    })
}

impl Database {
    pub async fn insert_api_key(
        &self,
        _key_provider: &dyn ExternalKeyProvider,
        id: &str,
        plaintext_key: &str,
        name: &str,
        created_at: &str,
    ) -> Result<(), DbError> {
        if id.trim().is_empty() || plaintext_key.is_empty() || name.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        // The `key` column is NOT NULL UNIQUE; it holds the hash, never the key.
        let key_hash = gateway_key_hash(plaintext_key);
        sqlx::query(
            "INSERT OR REPLACE INTO apiKeys (id, key, keyHash, name, machineId, isActive, createdAt, accessRestricted, accessAllow, rpmLimit, concurrentLimit) VALUES (?, ?, ?, ?, NULL, 1, ?, 0, NULL, ?, ?)",
        )
        .bind(id)
        .bind(&key_hash)
        .bind(&key_hash)
        .bind(name)
        .bind(created_at)
        .bind(DEFAULT_KEY_RPM_LIMIT)
        .bind(DEFAULT_KEY_CONCURRENT_LIMIT)
        .execute(&self.pool)
        .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn list_api_key_metadata(&self) -> Result<Vec<Value>, DbError> {
        let rows = sqlx::query(
            "SELECT id, name, machineId, isActive, createdAt, accessRestricted, accessAllow, dailyTokenLimit, monthlyTokenLimit, lifetimeTokenLimit, rpmLimit, concurrentLimit, privacyPolicy FROM apiKeys ORDER BY createdAt, id",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows.iter().map(api_key_metadata_from_row).collect())
    }

    pub async fn list_api_key_metadata_with_usage(&self, day: &str) -> Result<Vec<Value>, DbError> {
        let keys = self.list_api_key_metadata().await?;
        let usages = self.read_all_api_key_usages(day).await?;
        Ok(keys
            .into_iter()
            .map(|mut item| {
                let id = item.get("id").and_then(Value::as_str).unwrap_or("");
                let usage = usages.get(id).copied().unwrap_or(ApiKeyUsage {
                    daily_tokens: 0,
                    monthly_tokens: 0,
                    lifetime_tokens: 0,
                });
                if let Some(obj) = item.as_object_mut() {
                    obj.insert("usage".to_owned(), api_key_usage_json(usage));
                }
                item
            })
            .collect())
    }

    pub async fn get_api_key_metadata_with_usage(
        &self,
        id: &str,
        day: &str,
    ) -> Result<Option<Value>, DbError> {
        let Some(mut item) = self.get_api_key_metadata(id).await? else {
            return Ok(None);
        };
        let usage = self.read_api_key_usage(id, day).await?;
        if let Some(obj) = item.as_object_mut() {
            obj.insert("usage".to_owned(), api_key_usage_json(usage));
        }
        Ok(Some(item))
    }

    pub async fn get_api_key_metadata(&self, id: &str) -> Result<Option<Value>, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let row = sqlx::query(
            "SELECT id, name, machineId, isActive, createdAt, accessRestricted, accessAllow, dailyTokenLimit, monthlyTokenLimit, lifetimeTokenLimit, rpmLimit, concurrentLimit, privacyPolicy FROM apiKeys WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.as_ref().map(api_key_metadata_from_row))
    }

    pub async fn update_api_key_metadata(
        &self,
        id: &str,
        name: Option<&str>,
        is_active: Option<bool>,
        access_restricted: Option<bool>,
        access_allow: Option<Option<&str>>,
        limits: [Option<Option<i64>>; 5],
    ) -> Result<Option<Value>, DbError> {
        if id.trim().is_empty() || name.is_some_and(|n| n.trim().is_empty()) {
            return Err(DbError::InvalidInput);
        }
        if limits
            .iter()
            .flatten()
            .flatten()
            .any(|v| !(1..=9_007_199_254_740_991).contains(v))
        {
            return Err(DbError::InvalidInput);
        }
        let mut tx = self.pool.begin().await?;
        let existing = sqlx::query(
            "SELECT id, name, machineId, isActive, createdAt, accessRestricted, accessAllow, dailyTokenLimit, monthlyTokenLimit, lifetimeTokenLimit, rpmLimit, concurrentLimit, privacyPolicy FROM apiKeys WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&mut *tx)
        .await?;
        let Some(existing) = existing else {
            return Ok(None);
        };
        let next_name = name
            .map(str::to_owned)
            .unwrap_or_else(|| existing.get::<String, _>("name"));
        let next_active = is_active
            .map(|v| if v { 1i64 } else { 0i64 })
            .unwrap_or_else(|| existing.get::<i64, _>("isActive"));
        let next_restricted = access_restricted
            .map(|v| if v { 1i64 } else { 0i64 })
            .unwrap_or_else(|| existing.get::<i64, _>("accessRestricted"));
        let next_allow = match access_allow {
            Some(inner) => inner.map(str::to_owned),
            None => existing.get::<Option<String>, _>("accessAllow"),
        };
        sqlx::query(
            "UPDATE apiKeys SET name = ?, isActive = ?, accessRestricted = ?, accessAllow = ?, dailyTokenLimit = ?, monthlyTokenLimit = ?, lifetimeTokenLimit = ?, rpmLimit = ?, concurrentLimit = ? WHERE id = ?",
        )
        .bind(&next_name)
        .bind(next_active)
        .bind(next_restricted)
        .bind(&next_allow)
        .bind(limits[0].unwrap_or_else(|| existing.get::<Option<i64>, _>("dailyTokenLimit")))
        .bind(limits[1].unwrap_or_else(|| existing.get::<Option<i64>, _>("monthlyTokenLimit")))
        .bind(limits[2].unwrap_or_else(|| existing.get::<Option<i64>, _>("lifetimeTokenLimit")))
        .bind(limits[3].unwrap_or_else(|| existing.get::<Option<i64>, _>("rpmLimit")))
        .bind(limits[4].unwrap_or_else(|| existing.get::<Option<i64>, _>("concurrentLimit")))
        .bind(id)
        .execute(&mut *tx)
        .await?;
        let updated = sqlx::query(
            "SELECT id, name, machineId, isActive, createdAt, accessRestricted, accessAllow, dailyTokenLimit, monthlyTokenLimit, lifetimeTokenLimit, rpmLimit, concurrentLimit, privacyPolicy FROM apiKeys WHERE id = ?",
        )
        .bind(id)
        .fetch_one(&mut *tx)
        .await?;
        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(Some(api_key_metadata_from_row(&updated)))
    }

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

    pub async fn delete_api_key(&self, id: &str) -> Result<bool, DbError> {
        self.delete_row_by_id("DELETE FROM apiKeys WHERE id = ?", id)
            .await
    }

    pub async fn upsert_api_key(
        &self,
        _key_provider: &dyn ExternalKeyProvider,
        input: &ApiKeyInput,
    ) -> Result<(), DbError> {
        if input.id.trim().is_empty()
            || input.plaintext_key.is_empty()
            || input.name.trim().is_empty()
        {
            return Err(DbError::InvalidInput);
        }
        let key_hash = gateway_key_hash(&input.plaintext_key);
        sqlx::query(
            "INSERT OR REPLACE INTO apiKeys (id, key, keyHash, name, machineId, isActive, createdAt, accessRestricted, accessAllow, rpmLimit, concurrentLimit) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&input.id)
        .bind(&key_hash)
        .bind(&key_hash)
        .bind(&input.name)
        .bind(&input.machine_id)
        .bind(if input.is_active { 1i64 } else { 0i64 })
        .bind(&input.created_at)
        .bind(if input.access_restricted { 1i64 } else { 0i64 })
        .bind(&input.access_allow)
        .bind(DEFAULT_KEY_RPM_LIMIT)
        .bind(DEFAULT_KEY_CONCURRENT_LIMIT)
        .execute(&self.pool)
        .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn get_active_api_key_access_record(
        &self,
        id: &str,
    ) -> Result<Option<ApiKeyAccessRecord>, DbError> {
        if id.trim().is_empty() {
            return Ok(None);
        }
        let row = sqlx::query(
            "SELECT id, name, isActive, accessRestricted, accessAllow, dailyTokenLimit, monthlyTokenLimit, lifetimeTokenLimit, rpmLimit, concurrentLimit, privacyPolicy FROM apiKeys WHERE id = ? AND isActive = 1",
        )
        .bind(id.trim())
        .fetch_optional(&self.pool)
        .await?;
        Ok(row.map(|r| ApiKeyAccessRecord {
            id: r.get("id"),
            name: r.get("name"),
            is_active: r.get::<i64, _>("isActive") != 0,
            access_restricted: r.get::<i64, _>("accessRestricted") != 0,
            access_allow: r.get("accessAllow"),
            daily_token_limit: r.get("dailyTokenLimit"),
            monthly_token_limit: r.get("monthlyTokenLimit"),
            lifetime_token_limit: r.get("lifetimeTokenLimit"),
            rpm_limit: r.get("rpmLimit"),
            concurrent_limit: r.get("concurrentLimit"),
            privacy_policy: r.get("privacyPolicy"),
        }))
    }

    /// True when an active gateway key has this SHA-256 hash (see `gateway_key_hash`).
    pub async fn api_key_hash_exists(&self, hash: &str) -> Result<bool, DbError> {
        let row = sqlx::query("SELECT 1 FROM apiKeys WHERE keyHash = ? AND isActive = 1 LIMIT 1")
            .bind(hash)
            .fetch_optional(&self.pool)
            .await?;
        Ok(row.is_some())
    }

    pub async fn resolve_api_key_for_request(
        &self,
        raw_key: &str,
    ) -> Result<Option<ApiKeyAccessRecord>, DbError> {
        if raw_key.is_empty() {
            return Ok(None);
        }
        let candidate = gateway_key_hash(raw_key);
        let row = sqlx::query(
            "SELECT id, keyHash, name, isActive, accessRestricted, accessAllow, dailyTokenLimit, monthlyTokenLimit, lifetimeTokenLimit, rpmLimit, concurrentLimit, privacyPolicy FROM apiKeys WHERE keyHash = ? AND isActive = 1",
        )
        .bind(&candidate)
        .fetch_optional(&self.pool)
        .await?;
        let Some(row) = row else {
            return Ok(None);
        };
        let stored: String = row.get("keyHash");
        if !constant_time_eq(stored.as_bytes(), candidate.as_bytes()) {
            return Ok(None);
        }
        Ok(Some(ApiKeyAccessRecord {
            id: row.get("id"),
            name: row.get("name"),
            is_active: row.get::<i64, _>("isActive") != 0,
            access_restricted: row.get::<i64, _>("accessRestricted") != 0,
            access_allow: row.get("accessAllow"),
            daily_token_limit: row.get("dailyTokenLimit"),
            monthly_token_limit: row.get("monthlyTokenLimit"),
            lifetime_token_limit: row.get("lifetimeTokenLimit"),
            rpm_limit: row.get("rpmLimit"),
            concurrent_limit: row.get("concurrentLimit"),
            privacy_policy: row.get("privacyPolicy"),
        }))
    }
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

fn api_key_usage_json(usage: ApiKeyUsage) -> Value {
    json!({
        "dailyTokens": usage.daily_tokens,
        "monthlyTokens": usage.monthly_tokens,
        "lifetimeTokens": usage.lifetime_tokens,
    })
}

pub(crate) fn normalize_9router_api_key(item: &Value) -> Result<Value, DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let id = req_str(obj, "id")?;
    let key = req_str(obj, "key")?;
    if key.trim().is_empty() {
        return Err(DbError::InvalidInput);
    }
    let name = req_str(obj, "name")?;
    let is_active = bool_int(obj, "isActive", true) != 0;
    let created_at = obj
        .get("createdAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");
    let (access_restricted, access_allow) = parse_9router_key_access(obj)?;

    Ok(json!({
        "id": id,
        "key": key,
        "name": name,
        "machineId": obj.get("machineId").cloned().unwrap_or(Value::Null),
        "isActive": is_active,
        "createdAt": created_at,
        "accessRestricted": access_restricted,
        "accessAllow": access_allow,
    }))
}

fn parse_9router_key_access(
    obj: &serde_json::Map<String, Value>,
) -> Result<(bool, Value), DbError> {
    let Some(Value::Object(access)) = obj.get("access") else {
        return Ok((
            bool_int(obj, "accessRestricted", false) != 0,
            obj.get("accessAllow").cloned().unwrap_or(Value::Null),
        ));
    };
    let restricted = obj
        .get("accessRestricted")
        .and_then(Value::as_bool)
        .unwrap_or_else(|| {
            access
                .get("restricted")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        });
    let allow = if obj.contains_key("accessAllow") {
        obj.get("accessAllow").cloned().unwrap_or(Value::Null)
    } else if let Some(Value::Array(items)) = access.get("allow") {
        let patterns: Vec<&str> = items
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        if patterns.is_empty() {
            Value::Null
        } else {
            Value::String(serde_json::to_string(&patterns).map_err(|_| DbError::InvalidInput)?)
        }
    } else {
        Value::Null
    };
    Ok((restricted, allow))
}
