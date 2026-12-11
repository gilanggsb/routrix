use serde_json::{Value, json};
use sqlx::Row;

use crate::shared::db_core::{ComboInput, ComboRecord, Database, DbError, helpers::req_str};

fn combo_from_row(row: sqlx::sqlite::SqliteRow) -> Result<ComboRecord, DbError> {
    let raw_models: String = row.get("models");
    let models: Value =
        serde_json::from_str(&raw_models).map_err(|_| DbError::UnsupportedVersion)?;
    Ok(ComboRecord {
        id: row.get("id"),
        name: row.get("name"),
        kind: row.get("kind"),
        models,
        created_at: row.get("createdAt"),
        updated_at: row.get("updatedAt"),
    })
}

impl Database {
    pub async fn get_alias(&self, alias: &str) -> Result<Option<String>, DbError> {
        if alias.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let value: Option<String> =
            sqlx::query_scalar("SELECT value FROM kv WHERE scope = 'model_aliases' AND key = ?")
                .bind(alias)
                .fetch_optional(&self.pool)
                .await?;
        Ok(value)
    }

    pub async fn list_aliases(&self) -> Result<Vec<(String, String)>, DbError> {
        let rows =
            sqlx::query("SELECT key, value FROM kv WHERE scope = 'model_aliases' ORDER BY key")
                .fetch_all(&self.pool)
                .await?;
        Ok(rows
            .into_iter()
            .map(|row| (row.get::<String, _>("key"), row.get::<String, _>("value")))
            .collect())
    }

    pub async fn set_alias(&self, alias: &str, model: &str) -> Result<(), DbError> {
        if alias.trim().is_empty() || model.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        sqlx::query("INSERT OR REPLACE INTO kv (scope, key, value) VALUES ('model_aliases', ?, ?)")
            .bind(alias)
            .bind(model)
            .execute(&self.pool)
            .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn delete_alias(&self, alias: &str) -> Result<bool, DbError> {
        self.delete_row_by_id(
            "DELETE FROM kv WHERE scope = 'model_aliases' AND key = ?",
            alias,
        )
        .await
    }

    pub async fn list_available_model_ids(&self) -> Result<Vec<String>, DbError> {
        let mut models = Vec::new();
        for combo in self.list_combos().await? {
            if !models.contains(&combo.name) {
                models.push(combo.name);
            }
        }
        for scope in ["model_aliases", "custom_models"] {
            let entries: Vec<String> =
                sqlx::query_scalar("SELECT key FROM kv WHERE scope = ? ORDER BY key")
                    .bind(scope)
                    .fetch_all(&self.pool)
                    .await?;
            for entry in entries {
                if !models.contains(&entry) {
                    models.push(entry);
                }
            }
        }
        Ok(models)
    }

    pub async fn upsert_combo(&self, input: &ComboInput) -> Result<(), DbError> {
        if input.id.trim().is_empty() || input.name.trim().is_empty() || !input.models.is_array() {
            return Err(DbError::InvalidInput);
        }
        let encoded_models =
            serde_json::to_string(&input.models).map_err(|_| DbError::InvalidInput)?;
        let kind = if input.kind.trim().is_empty() {
            "fallback"
        } else {
            input.kind.trim()
        };
        sqlx::query(
            "INSERT OR REPLACE INTO combos (id, name, kind, models, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&input.id)
        .bind(&input.name)
        .bind(kind)
        .bind(encoded_models)
        .bind(&input.created_at)
        .bind(&input.updated_at)
        .execute(&self.pool)
        .await?;
        self.enforce_sidecar_modes()?;
        Ok(())
    }

    pub async fn list_combos(&self) -> Result<Vec<ComboRecord>, DbError> {
        let rows = sqlx::query(
            "SELECT id, name, kind, models, createdAt, updatedAt FROM combos ORDER BY createdAt, id",
        )
        .fetch_all(&self.pool)
        .await?;
        let mut combos = Vec::with_capacity(rows.len());
        for row in rows {
            combos.push(combo_from_row(row)?);
        }
        Ok(combos)
    }

    pub async fn get_combo(&self, id: &str) -> Result<Option<ComboRecord>, DbError> {
        if id.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        let row = sqlx::query(
            "SELECT id, name, kind, models, createdAt, updatedAt FROM combos WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        row.map(combo_from_row).transpose()
    }

    pub async fn delete_combo(&self, id: &str) -> Result<bool, DbError> {
        self.delete_row_by_id("DELETE FROM combos WHERE id = ?", id)
            .await
    }

    pub(crate) async fn expand_combo_or_single(
        &self,
        target: &str,
    ) -> Result<Vec<String>, DbError> {
        let row = sqlx::query("SELECT models FROM combos WHERE name = ? OR id = ?")
            .bind(target)
            .bind(target)
            .fetch_optional(&self.pool)
            .await?;
        let Some(row) = row else {
            return Ok(vec![target.to_owned()]);
        };
        let raw_models: String = row.get("models");
        let parsed: Value =
            serde_json::from_str(&raw_models).map_err(|_| DbError::UnsupportedVersion)?;
        let Some(arr) = parsed.as_array() else {
            return Err(DbError::UnsupportedVersion);
        };
        let mut out = Vec::new();
        for item in arr {
            match item {
                Value::String(s) if !s.trim().is_empty() => out.push(s.trim().to_owned()),
                Value::Object(map) => {
                    if let Some(m) = map.get("model").and_then(Value::as_str)
                        && !m.trim().is_empty()
                    {
                        out.push(m.trim().to_owned());
                    }
                }
                _ => {}
            }
        }
        Ok(out)
    }
}

pub(crate) async fn insert_combo_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let models = serde_json::to_string(obj.get("models").ok_or(DbError::InvalidInput)?)
        .map_err(|_| DbError::InvalidInput)?;
    sqlx::query(
        "INSERT INTO combos (id, name, kind, models, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(req_str(obj, "id")?)
    .bind(req_str(obj, "name")?)
    .bind(obj.get("kind").and_then(Value::as_str).unwrap_or("fallback"))
    .bind(models)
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

pub(crate) fn normalize_9router_combo(item: &Value) -> Result<Value, DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let id = req_str(obj, "id")?;
    let name = req_str(obj, "name")?;
    let models = obj.get("models").cloned().ok_or(DbError::InvalidInput)?;
    if !models.is_array() {
        return Err(DbError::InvalidInput);
    }
    let kind = obj
        .get("kind")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("fallback");
    let created_at = obj
        .get("createdAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");
    let updated_at = obj
        .get("updatedAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");

    Ok(json!({
        "id": id,
        "name": name,
        "kind": kind,
        "models": models,
        "createdAt": created_at,
        "updatedAt": updated_at,
    }))
}
