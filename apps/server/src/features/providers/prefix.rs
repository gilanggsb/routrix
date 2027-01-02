//! The model prefix of a provider, shared by all its connections. A custom node
//! keeps it in `data.prefix`; other providers keep it in the `kv` table.

use std::collections::{HashMap, HashSet};

use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::Row;

use crate::shared::{
    db_core::{Database, DbError, default_provider_base_url},
    http::{ApiError, ProductionState, authorize_mutation, map_db_error, request_json},
};

const SCOPE: &str = "provider_prefixes";
const GENERIC_PREFIX_WORDS: &[&str] = &[
    "router",
    "api",
    "proxy",
    "gateway",
    "cloud",
    "ai",
    "node",
    "provider",
    "compatible",
    "service",
    "server",
];

/// `^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$`
pub(crate) fn is_valid_prefix(prefix: &str) -> bool {
    prefix.len() <= 64
        && prefix.starts_with(|c: char| c.is_ascii_alphanumeric())
        && prefix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// Builds a short, readable prefix from a display name by dropping generic words.
pub(crate) fn suggest_auto_prefix_base(name: &str, fallback: &str) -> String {
    let tokens: Vec<String> = name
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let filtered: Vec<&str> = tokens
        .iter()
        .map(String::as_str)
        .filter(|token| !GENERIC_PREFIX_WORDS.contains(token))
        .collect();
    let kept: Vec<&str> = if filtered.is_empty() {
        tokens.iter().map(String::as_str).collect()
    } else {
        filtered
    };
    let candidate = match kept.as_slice() {
        [] => fallback.to_ascii_lowercase(),
        [single] => single.chars().take(12).collect(),
        [first, .., last] => {
            let head: String = first.chars().take(10).collect();
            let tail: String = last.chars().take(4).collect();
            format!("{head}-{tail}")
        }
    };
    let trimmed = candidate.trim_matches(['.', '_', '-']);
    if is_valid_prefix(trimmed) {
        trimmed.to_owned()
    } else {
        fallback.to_ascii_lowercase()
    }
}

fn text(value: &Value) -> Option<&str> {
    value
        .as_str()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

pub(crate) fn data_prefix(data: &Value) -> Option<&str> {
    text(&data["prefix"]).or_else(|| text(&data["providerSpecificData"]["prefix"]))
}

impl Database {
    pub(crate) async fn list_provider_prefixes(&self) -> Result<HashMap<String, String>, DbError> {
        let rows = sqlx::query("SELECT key, value FROM kv WHERE scope = ?")
            .bind(SCOPE)
            .fetch_all(&self.pool)
            .await?;
        Ok(rows
            .into_iter()
            .map(|row| (row.get("key"), row.get("value")))
            .collect())
    }

    /// True when another provider already answers to `prefix`.
    pub(crate) async fn prefix_taken(&self, owner: &str, prefix: &str) -> Result<bool, DbError> {
        let same = |other: &str| other.eq_ignore_ascii_case(prefix);
        if !same(owner) && default_provider_base_url(prefix).is_some() {
            return Ok(true);
        }
        let other = |id: &str| !id.eq_ignore_ascii_case(owner);
        let nodes = self.list_provider_nodes().await?;
        if nodes.iter().any(|node| {
            other(&node.id) && (same(&node.id) || data_prefix(&node.data).is_some_and(same))
        }) {
            return Ok(true);
        }
        if self
            .list_provider_prefixes()
            .await?
            .iter()
            .any(|(id, value)| other(id) && same(value))
        {
            return Ok(true);
        }
        Ok(self
            .list_provider_connections_redacted()
            .await?
            .iter()
            .any(|conn| {
                other(&conn.provider)
                    && (same(&conn.provider) || data_prefix(&conn.data).is_some_and(same))
            }))
    }

    /// The prefix the provider's models are listed under now.
    pub(crate) async fn effective_prefix(&self, provider: &str) -> Result<String, DbError> {
        if let Some(node) = self
            .list_provider_nodes()
            .await?
            .iter()
            .find(|node| node.id == provider)
            && let Some(prefix) = data_prefix(&node.data)
        {
            return Ok(prefix.to_owned());
        }
        if let Some(prefix) = self.list_provider_prefixes().await?.remove(provider) {
            return Ok(prefix);
        }
        Ok(self
            .list_provider_connections_redacted()
            .await?
            .iter()
            .filter(|conn| conn.provider == provider)
            .find_map(|conn| data_prefix(&conn.data).map(str::to_owned))
            .unwrap_or_else(|| provider.to_owned()))
    }

    /// Finds a unique short auto-prefix derived from `name` that does not collide with other providers.
    pub(crate) async fn unique_auto_prefix(
        &self,
        owner: &str,
        name: &str,
        fallback: &str,
    ) -> Result<String, DbError> {
        let base = suggest_auto_prefix_base(name, fallback);
        if !self.prefix_taken(owner, &base).await? {
            return Ok(base);
        }
        for index in 2u32.. {
            let suffix = format!("-{index}");
            let max_head = 64usize.saturating_sub(suffix.len());
            let head: String = base.chars().take(max_head).collect();
            let clean_head = head.trim_end_matches(['.', '_', '-']);
            let candidate = format!("{clean_head}{suffix}");
            if is_valid_prefix(&candidate) && !self.prefix_taken(owner, &candidate).await? {
                return Ok(candidate);
            }
        }
        unreachable!()
    }

    /// Stores the prefix of `provider` and renames its saved models in one
    /// transaction. `false` means a new name is taken and nothing was written.
    pub(crate) async fn change_provider_prefix(
        &self,
        provider: &str,
        old: &str,
        prefix: &str,
    ) -> Result<bool, DbError> {
        let is_node = self.get_provider_node(provider).await?.is_some();
        let mut tx = self.pool.begin().await?;
        if !rename_model_prefix(&mut tx, &[old, provider], prefix).await? {
            return Ok(false);
        }
        let query = if is_node {
            sqlx::query(
                "UPDATE providerNodes SET data = json_set(data, '$.prefix', ?) WHERE id = ?",
            )
            .bind(prefix)
            .bind(provider)
        } else {
            sqlx::query("INSERT OR REPLACE INTO kv (scope, key, value) VALUES (?, ?, ?)")
                .bind(SCOPE)
                .bind(provider)
                .bind(prefix)
        };
        query.execute(&mut *tx).await?;
        tx.commit().await?;
        self.enforce_sidecar_modes()?;
        Ok(true)
    }
}

/// `model` under the `new` prefix, when it is under one of the `old` ones.
fn renamed(model: &str, old: &[&str], new: &str) -> Option<String> {
    let (head, rest) = model.split_once('/')?;
    old.iter()
        .any(|prefix| head.eq_ignore_ascii_case(prefix) && !prefix.eq_ignore_ascii_case(new))
        .then(|| format!("{new}/{rest}"))
}

/// Moves the saved models of one provider from the `old` prefixes (the current
/// prefix, then the provider ID) to `new`. `false` means a new name is already
/// taken; the caller must then drop the transaction. A colliding `model_meta`
/// row of a model that is not saved anymore is deleted instead. Combos and API
/// key restrictions keep the names they hold.
pub(crate) async fn rename_model_prefix(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    old: &[&str],
    new: &str,
) -> Result<bool, DbError> {
    let rows = sqlx::query(
        "SELECT scope, key, value FROM kv WHERE scope IN ('model_aliases', 'custom_models', 'model_meta')",
    )
    .fetch_all(&mut **tx)
    .await?;
    let mut rows: Vec<(String, String, String)> = rows
        .iter()
        .map(|row| (row.get("scope"), row.get("key"), row.get("value")))
        .collect();
    let saved: HashSet<String> = rows
        .iter()
        .flat_map(|(scope, key, value)| match scope.as_str() {
            "model_aliases" => vec![key.clone(), value.clone()],
            "custom_models" => vec![key.clone()],
            _ => Vec::new(),
        })
        .collect();
    // Saved models move first, so a leftover row never takes their name.
    rows.sort_by_key(|(_, key, _)| !saved.contains(key));
    let mut leftovers: HashSet<String> = rows
        .iter()
        .filter(|(scope, key, _)| scope == "model_meta" && !saved.contains(key))
        .map(|(_, key, _)| key.clone())
        .collect();
    let mut deletes = Vec::new();
    let mut used: HashSet<(&str, String)> = rows
        .iter()
        .map(|(scope, key, _)| (scope.as_str(), key.clone()))
        .collect();
    let mut moves = Vec::new();
    for (scope, key, value) in &rows {
        let (next_key, next_value) = match scope.as_str() {
            "model_aliases" => {
                let Some(next) = renamed(value, old, new) else {
                    continue;
                };
                // A user alias keeps its own name; a model entry is named after its target.
                let next_key = if key == value { &next } else { key };
                (next_key.clone(), next)
            }
            "custom_models" => {
                let mut data: Value = serde_json::from_str(value).unwrap_or(Value::Null);
                let owner_field = ["providerAlias", "provider", "providerId"]
                    .into_iter()
                    .find(|field| text(&data[*field]).is_some());
                let owner = owner_field.and_then(|field| text(&data[field]));
                let is = |name: &str| owner.is_some_and(|owner| owner.eq_ignore_ascii_case(name));
                // Another provider's model ID may start with the same text.
                if owner.is_some() && !is(new) && !old.iter().any(|prefix| is(prefix)) {
                    continue;
                }
                // The provider ID (last in `old`) keeps resolving, so it stays.
                let owner_moves = old.split_last().is_some_and(|(id, prefixes)| {
                    !is(id) && !is(new) && prefixes.iter().any(|prefix| is(prefix))
                });
                let next_key = renamed(key, old, new);
                if next_key.is_none() && !owner_moves {
                    continue;
                }
                if let Some(field) = owner_field.filter(|_| owner_moves) {
                    data[field] = Value::from(new);
                }
                if let Some(next) = &next_key {
                    for field in ["id", "name"] {
                        if data[field].as_str() == Some(key) {
                            data[field] = Value::from(next.as_str());
                        }
                    }
                }
                let next_value = if data.is_null() {
                    value.clone()
                } else {
                    data.to_string()
                };
                (next_key.unwrap_or_else(|| key.clone()), next_value)
            }
            // Test results and capabilities follow the routed name.
            "model_meta" => {
                let Some(next) = renamed(key, old, new) else {
                    continue;
                };
                (next, value.clone())
            }
            _ => continue,
        };
        if next_key != *key && !used.insert((scope.as_str(), next_key.clone())) {
            if scope != "model_meta" {
                return Ok(false);
            }
            if !saved.contains(key) {
                deletes.push(key.clone());
                continue;
            }
            // `remove` frees the name once; a second saved model still conflicts.
            if !leftovers.remove(&next_key) {
                return Ok(false);
            }
            deletes.push(next_key.clone());
        }
        moves.push((scope, key, next_key, next_value));
    }
    for key in deletes {
        sqlx::query("DELETE FROM kv WHERE scope = 'model_meta' AND key = ?")
            .bind(key)
            .execute(&mut **tx)
            .await?;
    }
    for (scope, key, next_key, next_value) in moves {
        sqlx::query("UPDATE kv SET key = ?, value = ? WHERE scope = ? AND key = ?")
            .bind(next_key)
            .bind(next_value)
            .bind(scope)
            .bind(key)
            .execute(&mut **tx)
            .await?;
    }
    Ok(true)
}

pub(crate) fn rename_conflict() -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({ "error": "A saved model already has a name under that prefix. Remove it first." })),
    )
        .into_response()
}

pub(crate) fn prefix_conflict() -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({ "error": "That prefix is already used by another provider." })),
    )
        .into_response()
}

pub(crate) fn prefix_already_has_connections() -> Response {
    (
        StatusCode::CONFLICT,
        Json(json!({ "error": "Prefix can only be changed on the provider page when connections already exist." })),
    )
        .into_response()
}

pub(crate) async fn provider_prefix_put_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let result = async {
        let (db, _) = state.persistence()?;
        let value = request_json(request).await?;
        let prefix = text(&value["prefix"])
            .filter(|prefix| is_valid_prefix(prefix))
            .ok_or(ApiError::InvalidInput)?;
        // The check and the write must not interleave with another change.
        let _guard = state.credential_destination_lock.lock().await;
        let exists = default_provider_base_url(&id).is_some()
            || db
                .list_provider_nodes()
                .await
                .map_err(map_db_error)?
                .iter()
                .any(|node| node.id == id)
            || db
                .list_provider_connections_redacted()
                .await
                .map_err(map_db_error)?
                .iter()
                .any(|conn| conn.provider == id);
        if !exists {
            return Err(ApiError::NotFound);
        }
        let old = db.effective_prefix(&id).await.map_err(map_db_error)?;
        if old != prefix {
            if db.prefix_taken(&id, prefix).await.map_err(map_db_error)? {
                return Ok(prefix_conflict());
            }
            if !db
                .change_provider_prefix(&id, &old, prefix)
                .await
                .map_err(map_db_error)?
            {
                return Ok(rename_conflict());
            }
        }
        Ok::<Response, ApiError>(
            (
                StatusCode::OK,
                Json(json!({ "provider": id, "prefix": prefix })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

#[cfg(test)]
mod tests {
    use super::suggest_auto_prefix_base;

    #[test]
    fn auto_prefix_drops_generic_words_and_shortens_distinct_words() {
        for (name, expected) in [
            ("Weize Router", "weize"),
            ("Weize Router Premium", "weize-prem"),
            ("Weize Router Pro", "weize-pro"),
            ("Acme Proxy Fast", "acme-fast"),
            ("DeepSeek Cloud", "deepseek"),
            ("AI Proxy", "ai-prox"),
            ("---", "node"),
            ("SuperLongProviderName API", "superlongpro"),
        ] {
            assert_eq!(suggest_auto_prefix_base(name, "node"), expected, "{name}");
        }
    }
}
