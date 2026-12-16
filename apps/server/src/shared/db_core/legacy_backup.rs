use serde_json::Value;

use crate::shared::{
    keys::{ExternalKeyProvider, KeyMaterial, open_string, seal_string},
    storage::{
        open_sensitive_json_fields, project_settings_json, redact_sensitive_json_fields,
        seal_sensitive_json_fields,
    },
};

use super::{
    DbError,
    helpers::{bool_int, gateway_key_hash, opt_str, req_str},
};

pub(super) fn sanitize_legacy_db_backup(
    doc: &Value,
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
) -> Result<Value, DbError> {
    let mut sanitized = doc.clone();
    let Some(obj) = sanitized.as_object_mut() else {
        return Err(DbError::InvalidInput);
    };
    if let Some(settings) = obj.get_mut("settings") {
        let encoded = serde_json::to_string(settings).map_err(|_| DbError::InvalidInput)?;
        *settings = project_settings_json(Some(&encoded))?;
    }
    if let Some(Value::Array(connections)) = obj.get_mut("providerConnections") {
        for item in connections {
            if let Some(conn) = item.as_object_mut()
                && let Some(data) = conn.get_mut("data")
            {
                let _ = open_sensitive_json_fields(data, key_provider, true)?;
                seal_sensitive_json_fields(data, active_key)?;
            } else {
                redact_sensitive_json_fields(item);
            }
        }
    }
    if let Some(Value::Array(keys)) = obj.get_mut("apiKeys") {
        for item in keys {
            if let Some(row) = item.as_object_mut()
                && let Some(Value::String(raw_key)) = row.get_mut("key")
            {
                let (plaintext, _) = open_string(key_provider, raw_key, true)?;
                *raw_key = seal_string(active_key, &plaintext)?;
            }
        }
    }
    Ok(sanitized)
}

pub(super) async fn insert_legacy_connection(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let mut data = obj
        .get("data")
        .cloned()
        .unwrap_or_else(|| Value::Object(obj.clone()));
    if !data.is_object() {
        return Err(DbError::InvalidInput);
    }
    let _ = open_sensitive_json_fields(&mut data, key_provider, true)?;
    seal_sensitive_json_fields(&mut data, active_key)?;
    let encoded_data = serde_json::to_string(&data).map_err(|_| DbError::InvalidInput)?;
    sqlx::query(
        "INSERT INTO providerConnections (id, provider, authType, name, email, priority, isActive, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(req_str(obj, "id")?)
    .bind(req_str(obj, "provider")?)
    .bind(obj.get("authType").and_then(Value::as_str).unwrap_or("oauth"))
    .bind(obj.get("name").and_then(Value::as_str).unwrap_or("default"))
    .bind(opt_str(obj, "email")?)
    .bind(obj.get("priority").and_then(Value::as_i64).unwrap_or(0))
    .bind(bool_int(obj, "isActive", true))
    .bind(encoded_data)
    .bind(obj.get("createdAt").and_then(Value::as_str).unwrap_or("1970-01-01T00:00:00Z"))
    .bind(obj.get("updatedAt").and_then(Value::as_str).unwrap_or("1970-01-01T00:00:00Z"))
    .execute(&mut **tx)
    .await?;
    Ok(())
}

pub(super) async fn insert_legacy_api_key(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
    key_provider: &dyn ExternalKeyProvider,
    active_key: &KeyMaterial,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let raw_key = req_str(obj, "key")?;
    let (plaintext, _) = open_string(key_provider, raw_key, true)?;
    let sealed_key = seal_string(active_key, &plaintext)?;
    sqlx::query(
        "INSERT INTO apiKeys (id, key, keyHash, name, machineId, isActive, createdAt, accessRestricted, accessAllow) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(req_str(obj, "id")?)
    .bind(sealed_key)
    .bind(gateway_key_hash(&plaintext))
    .bind(req_str(obj, "name")?)
    .bind(opt_str(obj, "machineId")?)
    .bind(bool_int(obj, "isActive", true))
    .bind(obj.get("createdAt").and_then(Value::as_str).unwrap_or("1970-01-01T00:00:00Z"))
    .bind(bool_int(obj, "accessRestricted", false))
    .bind(opt_str(obj, "accessAllow")?)
    .execute(&mut **tx)
    .await?;
    Ok(())
}
