//! Encrypted environment store for upstream header values. A value is sealed at
//! rest and write-only: no route returns it. Connections refer to it as
//! `{{NAME}}` in `data.headers[].value`.

use axum::{
    Json,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};
use sqlx::Row;

use crate::shared::{
    db_core::{Database, DbError, ProviderConnectionRecord},
    http::{
        ApiError, ProductionState, authenticate_production, authorize_mutation,
        clear_cookie_on_denied, format_epoch_utc, map_db_error, request_json,
    },
    keys::{ExternalKeyProvider, KeyMaterial, open_string, seal_string},
};

use super::credential_destination::require_reauth;

const MAX_NAME_BYTES: usize = 64;
const MAX_VALUE_BYTES: usize = 4 * 1024;

/// `^[A-Z][A-Z0-9_]{0,63}$`
pub(crate) fn is_valid_name(name: &str) -> bool {
    name.len() <= MAX_NAME_BYTES
        && name.starts_with(|c: char| c.is_ascii_uppercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_')
}

#[derive(Debug)]
pub(crate) enum EnvVarError {
    Missing(String),
    Db(DbError),
}

/// Opens the stored value of `name`.
pub(crate) async fn resolve_env_var(
    db: &Database,
    keys: &dyn ExternalKeyProvider,
    name: &str,
) -> Result<String, EnvVarError> {
    let sealed: Option<String> =
        sqlx::query_scalar("SELECT value FROM providerEnvVars WHERE name = ?")
            .bind(name)
            .fetch_optional(&db.pool)
            .await
            .map_err(|error| EnvVarError::Db(error.into()))?;
    let sealed = sealed.ok_or_else(|| EnvVarError::Missing(name.to_owned()))?;
    let (value, _) =
        open_string(keys, &sealed, false).map_err(|error| EnvVarError::Db(error.into()))?;
    Ok(value)
}

/// Re-seals every value under `target_key` as part of a key rotation.
pub(crate) async fn rotate_env_vars(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    key_provider: &dyn ExternalKeyProvider,
    target_key: &KeyMaterial,
) -> Result<usize, DbError> {
    let rows = sqlx::query("SELECT name, value FROM providerEnvVars")
        .fetch_all(&mut **tx)
        .await?;
    for row in &rows {
        let name: String = row.get("name");
        let sealed: String = row.get("value");
        let (value, _) = open_string(key_provider, &sealed, false)?;
        sqlx::query("UPDATE providerEnvVars SET value = ? WHERE name = ?")
            .bind(seal_string(target_key, &value)?)
            .bind(name)
            .execute(&mut **tx)
            .await?;
    }
    Ok(rows.len())
}

/// Rows for a backup. A portable bundle carries the plaintext, because its
/// passphrase envelope seals it; a local one stays sealed with `active_key`.
pub(crate) async fn export_env_vars(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
    portable: bool,
) -> Result<Vec<Value>, DbError> {
    let rows =
        sqlx::query("SELECT name, value, createdAt, updatedAt FROM providerEnvVars ORDER BY name")
            .fetch_all(&mut **tx)
            .await?;
    let mut exported = Vec::with_capacity(rows.len());
    for row in &rows {
        let sealed: String = row.get("value");
        let (mut value, _) = open_string(key_provider, &sealed, false)?;
        if !portable {
            value = seal_string(active_key, &value)?;
        }
        exported.push(json!({
            "name": row.get::<String, _>("name"),
            "value": value,
            "createdAt": row.get::<String, _>("createdAt"),
            "updatedAt": row.get::<String, _>("updatedAt"),
        }));
    }
    Ok(exported)
}

/// Checks the rows of a bundle and seals their values with `active_key`.
pub(crate) fn validate_env_var_rows(
    items: &[Value],
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
    allow_legacy_plaintext: bool,
) -> Result<Vec<[String; 4]>, DbError> {
    items
        .iter()
        .map(|item| {
            let text = |field: &str| item[field].as_str().ok_or(DbError::InvalidInput);
            let name = text("name")?;
            if !is_valid_name(name) {
                return Err(DbError::InvalidInput);
            }
            let (value, _) = open_string(key_provider, text("value")?, allow_legacy_plaintext)?;
            if value.is_empty() || value.len() > MAX_VALUE_BYTES {
                return Err(DbError::InvalidInput);
            }
            Ok([
                name.to_owned(),
                seal_string(active_key, &value)?,
                text("createdAt")?.to_owned(),
                text("updatedAt")?.to_owned(),
            ])
        })
        .collect()
}

/// Replaces the store with rows made by [`validate_env_var_rows`].
pub(crate) async fn replace_env_vars(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    rows: &[[String; 4]],
) -> Result<(), DbError> {
    sqlx::query("DELETE FROM providerEnvVars")
        .execute(&mut **tx)
        .await?;
    for [name, sealed, created_at, updated_at] in rows {
        sqlx::query(
            "INSERT INTO providerEnvVars (name, value, createdAt, updatedAt) VALUES (?, ?, ?, ?)",
        )
        .bind(name)
        .bind(sealed)
        .bind(created_at)
        .bind(updated_at)
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
}

/// Connections with a header value that refers to `name`.
fn used_by(connections: &[ProviderConnectionRecord], name: &str) -> Vec<Value> {
    let reference = format!("{{{{{name}}}}}");
    connections
        .iter()
        .filter(|connection| {
            connection.data["headers"]
                .as_array()
                .is_some_and(|headers| {
                    headers.iter().any(|header| {
                        header["value"]
                            .as_str()
                            .is_some_and(|value| value.contains(&reference))
                    })
                })
        })
        .map(|connection| json!({"id": connection.id, "name": connection.name}))
        .collect()
}

fn env_var_json(name: &str, updated_at: &str, used_by: Vec<Value>) -> Value {
    json!({"name": name, "updatedAt": updated_at, "usedBy": used_by})
}

fn error_response(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({"error": message}))).into_response()
}

fn not_found() -> Response {
    error_response(StatusCode::NOT_FOUND, "environment variable not found")
}

fn sealed_value(body: &Value, keys: &dyn ExternalKeyProvider) -> Result<String, ApiError> {
    let value = body
        .get("value")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty() && value.len() <= MAX_VALUE_BYTES)
        .ok_or(ApiError::InvalidInput)?;
    let key = keys.active_key().map_err(|_| ApiError::Unavailable)?;
    seal_string(&key, value).map_err(|_| ApiError::Internal)
}

async fn list_env_vars(db: &Database) -> Result<Vec<Value>, DbError> {
    let rows = sqlx::query("SELECT name, updatedAt FROM providerEnvVars ORDER BY name")
        .fetch_all(&db.pool)
        .await?;
    let connections = db.list_provider_connections_redacted().await?;
    Ok(rows
        .iter()
        .map(|row| {
            let name: String = row.get("name");
            let used_by = used_by(&connections, &name);
            env_var_json(&name, &row.get::<String, _>("updatedAt"), used_by)
        })
        .collect())
}

pub(crate) async fn provider_env_get_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match list_env_vars(&db).await {
        Ok(items) => (StatusCode::OK, Json(items)).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn provider_env_post_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let authenticated = match authorize_mutation(&state, &headers) {
        Ok(authenticated) => authenticated,
        Err(error) => return error.into_response(),
    };
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        require_reauth(&state, &authenticated, &headers).await?;
        let body = request_json(request).await?;
        let name = body
            .get("name")
            .and_then(Value::as_str)
            .filter(|name| is_valid_name(name))
            .ok_or(ApiError::InvalidInput)?;
        let sealed = sealed_value(&body, keys.as_ref())?;
        let (_, now) = format_epoch_utc(state.clock.now());
        let inserted = sqlx::query(
            "INSERT INTO providerEnvVars (name, value, createdAt, updatedAt) VALUES (?, ?, ?, ?) ON CONFLICT(name) DO NOTHING",
        )
        .bind(name)
        .bind(sealed)
        .bind(&now)
        .bind(&now)
        .execute(&db.pool)
        .await
        .map_err(|error| map_db_error(error.into()))?;
        if inserted.rows_affected() == 0 {
            return Ok(error_response(
                StatusCode::CONFLICT,
                "environment variable already exists",
            ));
        }
        db.enforce_sidecar_modes().map_err(map_db_error)?;
        // A connection may already refer to this name.
        let connections = db
            .list_provider_connections_redacted()
            .await
            .map_err(map_db_error)?;
        let saved = env_var_json(name, &now, used_by(&connections, name));
        Ok::<Response, ApiError>((StatusCode::CREATED, Json(saved)).into_response())
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn provider_env_put_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(name): Path<String>,
    request: Request,
) -> Response {
    let authenticated = match authorize_mutation(&state, &headers) {
        Ok(authenticated) => authenticated,
        Err(error) => return error.into_response(),
    };
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        require_reauth(&state, &authenticated, &headers).await?;
        if !is_valid_name(&name) {
            return Err(ApiError::InvalidInput);
        }
        let body = request_json(request).await?;
        let sealed = sealed_value(&body, keys.as_ref())?;
        let (_, now) = format_epoch_utc(state.clock.now());
        let updated =
            sqlx::query("UPDATE providerEnvVars SET value = ?, updatedAt = ? WHERE name = ?")
                .bind(sealed)
                .bind(&now)
                .bind(&name)
                .execute(&db.pool)
                .await
                .map_err(|error| map_db_error(error.into()))?;
        if updated.rows_affected() == 0 {
            return Ok(not_found());
        }
        db.enforce_sidecar_modes().map_err(map_db_error)?;
        let connections = db
            .list_provider_connections_redacted()
            .await
            .map_err(map_db_error)?;
        let saved = env_var_json(&name, &now, used_by(&connections, &name));
        Ok::<Response, ApiError>((StatusCode::OK, Json(saved)).into_response())
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn provider_env_delete_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(name): Path<String>,
) -> Response {
    let authenticated = match authorize_mutation(&state, &headers) {
        Ok(authenticated) => authenticated,
        Err(error) => return error.into_response(),
    };
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        require_reauth(&state, &authenticated, &headers).await?;
        // Connection writes hold this lock, so none can add a reference here.
        let _guard = state.credential_destination_lock.lock().await;
        let connections = db
            .list_provider_connections_redacted()
            .await
            .map_err(map_db_error)?;
        let used_by = used_by(&connections, &name);
        if !used_by.is_empty() {
            let body = json!({"error": "environment variable is in use", "usedBy": used_by});
            return Ok((StatusCode::CONFLICT, Json(body)).into_response());
        }
        let deleted = sqlx::query("DELETE FROM providerEnvVars WHERE name = ?")
            .bind(&name)
            .execute(&db.pool)
            .await
            .map_err(|error| map_db_error(error.into()))?;
        if deleted.rows_affected() == 0 {
            return Ok(not_found());
        }
        db.enforce_sidecar_modes().map_err(map_db_error)?;
        Ok::<Response, ApiError>(
            (StatusCode::OK, Json(json!({"deleted": true, "name": name}))).into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

#[cfg(test)]
mod tests {
    use super::is_valid_name;

    #[test]
    fn names_follow_the_env_pattern() {
        let longest = "A".repeat(64);
        for name in ["A", "X_1", longest.as_str()] {
            assert!(is_valid_name(name), "{name}");
        }
        let too_long = "A".repeat(65);
        for name in ["", "_A", "1A", "a", "Ab", "A-B", "A B", "É", &too_long] {
            assert!(!is_valid_name(name), "{name}");
        }
    }
}
