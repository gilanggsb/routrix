use serde_json::{Value, json};

use crate::shared::db_core::{
    DbError,
    helpers::{bool_int, non_empty_trimmed_str, pack_data_excluding, req_str},
};

const CONNECTION_TOP_LEVEL_KEYS: &[&str] = &[
    "id",
    "provider",
    "authType",
    "name",
    "email",
    "priority",
    "isActive",
    "createdAt",
    "updatedAt",
];

pub(crate) fn normalize_9router_connection(item: &Value) -> Result<Value, DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let id = req_str(obj, "id")?;
    let provider = req_str(obj, "provider")?;
    let auth_type = obj
        .get("authType")
        .and_then(Value::as_str)
        .unwrap_or("apikey");
    let name = obj.get("name").and_then(Value::as_str).unwrap_or("default");
    let priority = obj.get("priority").and_then(Value::as_i64).unwrap_or(0);
    let is_active = bool_int(obj, "isActive", true) != 0;
    let created_at = obj
        .get("createdAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");
    let updated_at = obj
        .get("updatedAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");

    let mut data = match obj.get("data") {
        Some(Value::Object(map)) => map.clone(),
        Some(_) => return Err(DbError::InvalidInput),
        None => pack_data_excluding(obj, CONNECTION_TOP_LEVEL_KEYS),
    };
    promote_legacy_provider_specific_fields(&mut data);

    Ok(json!({
        "id": id,
        "provider": provider,
        "authType": auth_type,
        "name": name,
        "email": obj.get("email").cloned().unwrap_or(Value::Null),
        "priority": priority,
        "isActive": is_active,
        "data": Value::Object(data),
        "createdAt": created_at,
        "updatedAt": updated_at,
    }))
}

fn promote_legacy_provider_specific_fields(data: &mut serde_json::Map<String, Value>) {
    let Some(Value::Object(specific)) = data.get("providerSpecificData").cloned() else {
        return;
    };
    if non_empty_trimmed_str(data.get("baseUrl")).is_none()
        && let Some(url) = non_empty_trimmed_str(specific.get("baseUrl"))
    {
        data.insert("baseUrl".to_owned(), Value::String(url));
    }
    if non_empty_trimmed_str(data.get("prefix")).is_none()
        && let Some(prefix) = non_empty_trimmed_str(specific.get("prefix"))
    {
        data.insert("prefix".to_owned(), Value::String(prefix));
    }
    if specific
        .get("connectionProxyEnabled")
        .and_then(Value::as_bool)
        == Some(true)
        && non_empty_trimmed_str(data.get("proxyUrl")).is_none()
        && let Some(proxy_url) = non_empty_trimmed_str(specific.get("connectionProxyUrl"))
    {
        data.insert("proxyUrl".to_owned(), Value::String(proxy_url));
    }
}

pub(crate) fn normalize_9router_node(item: &Value) -> Result<Value, DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let id = req_str(obj, "id")?;
    let node_type = req_str(obj, "type")?;
    let name = req_str(obj, "name")?;
    let created_at = obj
        .get("createdAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");
    let updated_at = obj
        .get("updatedAt")
        .and_then(Value::as_str)
        .unwrap_or("1970-01-01T00:00:00Z");

    let data = match obj.get("data") {
        Some(Value::Object(map)) => map.clone(),
        Some(_) => return Err(DbError::InvalidInput),
        None => pack_data_excluding(obj, &["id", "type", "name", "createdAt", "updatedAt"]),
    };

    Ok(json!({
        "id": id,
        "type": node_type,
        "name": name,
        "data": Value::Object(data),
        "createdAt": created_at,
        "updatedAt": updated_at,
    }))
}
