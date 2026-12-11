use serde_json::{Map, Value, json};

use crate::{
    features::providers::validate_outbound_urls_in_json,
    shared::db_core::{
        DbError, ProxyEndpointConfig,
        helpers::{bool_int, opt_str, pack_data_excluding, req_str},
    },
};

pub(crate) async fn insert_proxy_pool_row(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    item: &Value,
) -> Result<(), DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let data_val = obj.get("data").ok_or(DbError::InvalidInput)?;
    validate_outbound_urls_in_json(data_val, false)?;
    insert_proxy_pool_row_with_data(tx, obj, data_val).await
}

pub(crate) async fn insert_proxy_pool_row_with_data(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    obj: &Map<String, Value>,
    data_val: &Value,
) -> Result<(), DbError> {
    let data = serde_json::to_string(data_val).map_err(|_| DbError::InvalidInput)?;
    sqlx::query(
        "INSERT INTO proxyPools (id, isActive, testStatus, data, createdAt, updatedAt) VALUES (?, ?, ?, ?, ?, ?)",
    )
    .bind(req_str(obj, "id")?)
    .bind(bool_int(obj, "isActive", true))
    .bind(opt_str(obj, "testStatus")?)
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

pub(crate) fn proxy_endpoint_from_json(data: &Value) -> Option<ProxyEndpointConfig> {
    let obj = data.as_object()?;
    let url = obj
        .get("proxyUrl")
        .or_else(|| obj.get("proxy_url"))
        .or_else(|| obj.get("url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)?;
    let username = obj
        .get("username")
        .or_else(|| obj.get("proxyUsername"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let password = obj
        .get("password")
        .or_else(|| obj.get("proxyPassword"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Some(ProxyEndpointConfig {
        url,
        username,
        password,
    })
}

pub(crate) fn resolve_candidate_proxy(
    data_obj: Option<&Map<String, Value>>,
    active_pools: &[(String, ProxyEndpointConfig)],
) -> Option<ProxyEndpointConfig> {
    if let Some(obj) = data_obj {
        if let Some(cfg) = direct_proxy_from_obj(obj) {
            return Some(cfg);
        }
        if let Some(pool_id) = obj
            .get("proxyPoolId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            && let Some((_, cfg)) = active_pools.iter().find(|(id, _)| id == pool_id)
        {
            return Some(cfg.clone());
        }
        if let Some(cfg) = legacy_connection_proxy_from_obj(obj) {
            return Some(cfg);
        }
    }
    active_pools.first().map(|(_, cfg)| cfg.clone())
}

fn direct_proxy_from_obj(obj: &Map<String, Value>) -> Option<ProxyEndpointConfig> {
    let url = obj
        .get("proxyUrl")
        .or_else(|| obj.get("proxy_url"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    let username = obj
        .get("proxyUsername")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    let password = obj
        .get("proxyPassword")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);
    Some(ProxyEndpointConfig {
        url: url.to_owned(),
        username,
        password,
    })
}

fn legacy_connection_proxy_from_obj(obj: &Map<String, Value>) -> Option<ProxyEndpointConfig> {
    let specific = obj.get("providerSpecificData").and_then(Value::as_object)?;
    if specific
        .get("connectionProxyEnabled")
        .and_then(Value::as_bool)
        != Some(true)
    {
        return None;
    }
    let url = specific
        .get("connectionProxyUrl")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())?;
    Some(ProxyEndpointConfig {
        url: url.to_owned(),
        username: None,
        password: None,
    })
}

pub(crate) fn normalize_9router_proxy_pool(item: &Value) -> Result<Value, DbError> {
    let obj = item.as_object().ok_or(DbError::InvalidInput)?;
    let id = req_str(obj, "id")?;
    let is_active = bool_int(obj, "isActive", true) != 0;
    let test_status = obj.get("testStatus").cloned().unwrap_or(Value::Null);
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
        None => pack_data_excluding(
            obj,
            &["id", "isActive", "testStatus", "createdAt", "updatedAt"],
        ),
    };

    Ok(json!({
        "id": id,
        "isActive": is_active,
        "testStatus": test_status,
        "data": Value::Object(data),
        "createdAt": created_at,
        "updatedAt": updated_at,
    }))
}
