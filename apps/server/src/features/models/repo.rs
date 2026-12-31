use std::collections::HashSet;

use serde_json::{Value, json};
use sqlx::Row;

use crate::shared::db_core::{
    ComboInput, ComboRecord, Database, DbError, ProviderConnectionRecord, ProviderNodeRecord,
    helpers::req_str,
};

pub const MAX_BULK_DELETE_ALIASES: usize = 500;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BulkDeleteAliasesResult {
    pub deleted: Vec<String>,
    pub not_found: Vec<String>,
    pub removed_aliases: Vec<String>,
    pub updated_combos: Vec<String>,
}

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
        let deleted = self
            .delete_row_by_id(
                "DELETE FROM kv WHERE scope = 'model_aliases' AND key = ?",
                alias,
            )
            .await?;
        if deleted {
            self.delete_model_meta(alias).await?;
        }
        Ok(deleted)
    }

    pub async fn delete_aliases_bulk(
        &self,
        aliases: &[String],
        cleanup_references: bool,
        updated_at: &str,
    ) -> Result<BulkDeleteAliasesResult, DbError> {
        let unique = dedup_bulk_aliases(aliases)?;
        let mut tx = self.pool.begin().await?;
        let mut deleted = Vec::new();
        let mut not_found = Vec::new();

        for alias in unique {
            let affected = sqlx::query("DELETE FROM kv WHERE scope = 'model_aliases' AND key = ?")
                .bind(&alias)
                .execute(&mut *tx)
                .await?
                .rows_affected();
            if affected > 0 {
                sqlx::query("DELETE FROM kv WHERE scope = 'model_meta' AND key = ?")
                    .bind(&alias)
                    .execute(&mut *tx)
                    .await?;
                deleted.push(alias);
            } else {
                not_found.push(alias);
            }
        }

        let (removed_aliases, updated_combos) = if cleanup_references && !deleted.is_empty() {
            let (removed, all_removed) = cleanup_referencing_aliases(&mut tx, &deleted).await?;
            let combos = cleanup_referencing_combos(&mut tx, &all_removed, updated_at).await?;
            (removed, combos)
        } else {
            (Vec::new(), Vec::new())
        };

        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(BulkDeleteAliasesResult {
            deleted,
            not_found,
            removed_aliases,
            updated_combos,
        })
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

    pub async fn list_custom_model_entries(&self) -> Result<Vec<Value>, DbError> {
        let rows =
            sqlx::query("SELECT key, value FROM kv WHERE scope = 'custom_models' ORDER BY key")
                .fetch_all(&self.pool)
                .await?;
        let nodes = self.list_provider_nodes().await?;
        let mut connections = self.list_provider_connections_redacted().await?;
        let prefixes = self.list_provider_prefixes().await?;
        for conn in &mut connections {
            if let Some(prefix) = prefixes.get(&conn.provider) {
                conn.data["prefix"] = Value::String(prefix.clone());
            }
        }

        let mut entries = Vec::with_capacity(rows.len());
        for row in rows {
            let raw_id: String = row.get("key");
            let raw_value: String = row.get("value");
            let parsed_value = serde_json::from_str::<Value>(&raw_value).unwrap_or(Value::Null);
            let provider_alias = parsed_value
                .as_object()
                .and_then(|obj| {
                    non_empty_str(
                        obj.get("providerAlias")
                            .or_else(|| obj.get("provider"))
                            .or_else(|| obj.get("providerId")),
                    )
                })
                .map(str::to_owned);

            let (prefix, provider_name) = match provider_alias.as_deref() {
                Some(alias) => resolve_custom_model_provider(alias, &nodes, &connections),
                None => (None, None),
            };
            let scoped_id = match prefix.as_deref() {
                Some(p) => prefix_model_id(p, &raw_id),
                None => raw_id.clone(),
            };
            entries.push(json!({
                "rawId": raw_id,
                "scopedId": scoped_id,
                "providerAlias": provider_alias,
                "providerName": provider_name,
                "prefix": prefix,
            }));
        }
        Ok(entries)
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

fn dedup_bulk_aliases(aliases: &[String]) -> Result<Vec<String>, DbError> {
    if aliases.is_empty() || aliases.len() > MAX_BULK_DELETE_ALIASES {
        return Err(DbError::InvalidInput);
    }
    let mut seen = HashSet::with_capacity(aliases.len());
    let mut out = Vec::with_capacity(aliases.len());
    for alias in aliases {
        if alias.trim().is_empty() {
            return Err(DbError::InvalidInput);
        }
        if seen.insert(alias.clone()) {
            out.push(alias.clone());
        }
    }
    Ok(out)
}

/// Removes remaining aliases that point to deleted aliases, following chains safely against cycles.
async fn cleanup_referencing_aliases(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    deleted: &[String],
) -> Result<(Vec<String>, HashSet<String>), DbError> {
    let rows =
        sqlx::query("SELECT key, value FROM kv WHERE scope = 'model_aliases' ORDER BY key")
            .fetch_all(&mut **tx)
            .await?;
    let remaining: Vec<(String, String)> = rows
        .into_iter()
        .map(|row| (row.get("key"), row.get("value")))
        .collect();
    let mut all_removed: HashSet<String> = deleted.iter().cloned().collect();
    let mut removed = Vec::new();
    let mut changed = true;
    while changed {
        changed = false;
        for (key, value) in &remaining {
            if all_removed.contains(key) {
                continue;
            }
            if all_removed.contains(value.trim()) {
                all_removed.insert(key.clone());
                removed.push(key.clone());
                changed = true;
            }
        }
    }
    for alias in &removed {
        sqlx::query("DELETE FROM kv WHERE scope = 'model_aliases' AND key = ?")
            .bind(alias)
            .execute(&mut **tx)
            .await?;
        sqlx::query("DELETE FROM kv WHERE scope = 'model_meta' AND key = ?")
            .bind(alias)
            .execute(&mut **tx)
            .await?;
    }
    Ok((removed, all_removed))
}

fn combo_entry_matches_removed(entry: &Value, all_removed: &HashSet<String>) -> bool {
    match entry {
        Value::String(s) => all_removed.contains(s.trim()),
        Value::Object(map) => map
            .get("model")
            .and_then(Value::as_str)
            .is_some_and(|m| all_removed.contains(m.trim())),
        _ => false,
    }
}

/// Drops removed model/alias entries from combos while keeping every combo row intact.
async fn cleanup_referencing_combos(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    all_removed: &HashSet<String>,
    updated_at: &str,
) -> Result<Vec<String>, DbError> {
    let rows = sqlx::query("SELECT id, name, models FROM combos ORDER BY createdAt, id")
        .fetch_all(&mut **tx)
        .await?;
    let mut updated = Vec::new();
    for row in rows {
        let id: String = row.get("id");
        let name: String = row.get("name");
        let raw_models: String = row.get("models");
        let parsed: Value =
            serde_json::from_str(&raw_models).map_err(|_| DbError::UnsupportedVersion)?;
        let Some(arr) = parsed.as_array() else {
            return Err(DbError::UnsupportedVersion);
        };
        let kept: Vec<Value> = arr
            .iter()
            .filter(|entry| !combo_entry_matches_removed(entry, all_removed))
            .cloned()
            .collect();
        if kept.len() == arr.len() {
            continue;
        }
        let encoded = serde_json::to_string(&kept).map_err(|_| DbError::InvalidInput)?;
        sqlx::query("UPDATE combos SET models = ?, updatedAt = ? WHERE id = ?")
            .bind(encoded)
            .bind(updated_at)
            .bind(&id)
            .execute(&mut **tx)
            .await?;
        updated.push(name);
    }
    Ok(updated)
}

fn non_empty_str(value: Option<&Value>) -> Option<&str> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn extract_node_prefix(node: &ProviderNodeRecord) -> Option<String> {
    non_empty_str(node.data.get("prefix")).map(str::to_owned)
}

fn extract_connection_prefix(conn: &ProviderConnectionRecord) -> Option<String> {
    non_empty_str(conn.data.get("prefix"))
        .or_else(|| {
            conn.data
                .get("providerSpecificData")
                .and_then(|s| non_empty_str(s.get("prefix")))
        })
        .map(str::to_owned)
}

fn resolve_custom_model_provider(
    alias: &str,
    nodes: &[ProviderNodeRecord],
    connections: &[ProviderConnectionRecord],
) -> (Option<String>, Option<String>) {
    if let Some(node) = nodes.iter().find(|n| {
        n.id.eq_ignore_ascii_case(alias)
            || n.name.eq_ignore_ascii_case(alias)
            || extract_node_prefix(n).is_some_and(|p| p.eq_ignore_ascii_case(alias))
    }) {
        let prefix = extract_node_prefix(node)
            .or_else(|| {
                connections
                    .iter()
                    .find(|c| c.provider.eq_ignore_ascii_case(&node.id))
                    .and_then(extract_connection_prefix)
            })
            .unwrap_or_else(|| node.id.clone());
        return (Some(prefix), Some(node.name.clone()));
    }

    if let Some(conn) = connections.iter().find(|c| {
        c.id.eq_ignore_ascii_case(alias)
            || c.provider.eq_ignore_ascii_case(alias)
            || c.name.eq_ignore_ascii_case(alias)
            || extract_connection_prefix(c).is_some_and(|p| p.eq_ignore_ascii_case(alias))
    }) {
        let linked_node = nodes.iter().find(|n| {
            n.id.eq_ignore_ascii_case(&conn.provider)
                || non_empty_str(conn.data.get("nodeId"))
                    .is_some_and(|nid| n.id.eq_ignore_ascii_case(nid))
        });
        let prefix = extract_connection_prefix(conn)
            .or_else(|| linked_node.and_then(extract_node_prefix))
            .unwrap_or_else(|| conn.provider.clone());
        let name = linked_node
            .map(|n| n.name.clone())
            .unwrap_or_else(|| conn.name.clone());
        return (Some(prefix), Some(name));
    }

    (Some(alias.to_owned()), None)
}

fn prefix_model_id(prefix: &str, raw_id: &str) -> String {
    let clean_prefix = prefix.trim().trim_end_matches('/');
    let clean_id = raw_id.trim();
    if clean_prefix.is_empty() {
        return clean_id.to_owned();
    }
    let marker = format!("{clean_prefix}/");
    if clean_id.len() >= marker.len() && clean_id[..marker.len()].eq_ignore_ascii_case(&marker) {
        clean_id.to_owned()
    } else {
        format!("{clean_prefix}/{clean_id}")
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
