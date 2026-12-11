use std::collections::BTreeMap;

use serde_json::{Map, Value, json};

use crate::{
    features::{
        keys::normalize_9router_api_key,
        models::normalize_9router_combo,
        providers::{normalize_9router_connection, normalize_9router_node},
        proxy_pools::normalize_9router_proxy_pool,
    },
    shared::db_core::{DbError, EXPORT_FORMAT_V1, MAX_IMPORT_ROWS, SCHEMA_VERSION},
};

pub(crate) fn is_legacy_9router_payload(object: &Map<String, Value>) -> bool {
    !object.contains_key("format")
        && !object.contains_key("schemaVersion")
        && [
            "providerConnections",
            "providerNodes",
            "apiKeys",
            "combos",
            "modelAliases",
            "customModels",
            "settings",
        ]
        .iter()
        .any(|key| object.contains_key(*key))
}

fn optional_array<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a [Value], DbError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(&[]),
        Some(Value::Array(items)) => {
            if items.len() > MAX_IMPORT_ROWS {
                return Err(DbError::InvalidInput);
            }
            Ok(items.as_slice())
        }
        _ => Err(DbError::InvalidInput),
    }
}

pub(crate) fn normalize_9router_import_payload(
    object: &Map<String, Value>,
) -> Result<Value, DbError> {
    let mut settings = match object.get("settings") {
        None | Some(Value::Null) => Map::new(),
        Some(Value::Object(map)) => map.clone(),
        _ => return Err(DbError::InvalidInput),
    };
    settings.remove("password");
    settings.remove("oidcClientSecret");
    settings.remove("mitmSudoEncrypted");
    settings.remove("mitmSudoConfigured");

    let connections = normalize_array(object, "providerConnections", normalize_9router_connection)?;
    let nodes = normalize_array(object, "providerNodes", normalize_9router_node)?;
    let pools = normalize_array(object, "proxyPools", normalize_9router_proxy_pool)?;
    let keys = normalize_array(object, "apiKeys", normalize_9router_api_key)?;
    let combos = normalize_array(object, "combos", normalize_9router_combo)?;

    let mut kv: Vec<Value> = optional_array(object, "kv")?.to_vec();
    append_9router_aliases(object, &mut kv)?;
    append_9router_pricing(object, &mut kv)?;
    append_9router_custom_models(object, &mut kv)?;
    if kv.len() > MAX_IMPORT_ROWS {
        return Err(DbError::InvalidInput);
    }

    Ok(json!({
        "format": EXPORT_FORMAT_V1,
        "schemaVersion": SCHEMA_VERSION,
        "settings": Value::Object(settings),
        "providerConnections": connections,
        "providerNodes": nodes,
        "proxyPools": pools,
        "apiKeys": keys,
        "combos": combos,
        "kv": kv,
        "usageHistory": optional_array(object, "usageHistory")?.to_vec(),
        "usageDaily": optional_array(object, "usageDaily")?.to_vec(),
        "requestDetails": optional_array(object, "requestDetails")?.to_vec(),
    }))
}

fn normalize_array<F>(
    object: &Map<String, Value>,
    key: &str,
    map_fn: F,
) -> Result<Vec<Value>, DbError>
where
    F: Fn(&Value) -> Result<Value, DbError>,
{
    let raw = optional_array(object, key)?;
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        out.push(map_fn(item)?);
    }
    Ok(out)
}

fn append_9router_aliases(object: &Map<String, Value>, kv: &mut Vec<Value>) -> Result<(), DbError> {
    let Some(aliases_val) = object.get("modelAliases") else {
        return Ok(());
    };
    if aliases_val.is_null() {
        return Ok(());
    }
    let aliases = aliases_val.as_object().ok_or(DbError::InvalidInput)?;
    for (alias, target) in aliases {
        let trimmed_alias = alias.trim();
        let target_str = target
            .as_str()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(DbError::InvalidInput)?;
        if trimmed_alias.is_empty() {
            return Err(DbError::InvalidInput);
        }
        kv.push(json!({
            "scope": "model_aliases",
            "key": trimmed_alias,
            "value": target_str,
        }));
    }
    Ok(())
}

fn append_9router_pricing(object: &Map<String, Value>, kv: &mut Vec<Value>) -> Result<(), DbError> {
    let Some(pricing_val) = object.get("pricing") else {
        return Ok(());
    };
    if pricing_val.is_null() {
        return Ok(());
    }
    let pricing = pricing_val.as_object().ok_or(DbError::InvalidInput)?;
    for (model_key, rate_val) in pricing {
        let trimmed_key = model_key.trim();
        if trimmed_key.is_empty() {
            return Err(DbError::InvalidInput);
        }
        let rate_obj = rate_val.as_object().ok_or(DbError::InvalidInput)?;
        let input = rate_obj
            .get("input")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .ok_or(DbError::InvalidInput)?;
        let output = rate_obj
            .get("output")
            .and_then(Value::as_f64)
            .filter(|v| v.is_finite() && *v >= 0.0)
            .ok_or(DbError::InvalidInput)?;
        let encoded = serde_json::to_string(&json!({ "input": input, "output": output }))
            .map_err(|_| DbError::InvalidInput)?;
        kv.push(json!({
            "scope": "pricing",
            "key": trimmed_key,
            "value": encoded,
        }));
    }
    Ok(())
}

fn append_9router_custom_models(
    object: &Map<String, Value>,
    kv: &mut Vec<Value>,
) -> Result<(), DbError> {
    let raw_custom = optional_array(object, "customModels")?;
    let mut seen_custom = BTreeMap::new();
    for item in raw_custom {
        let obj = item.as_object().ok_or(DbError::InvalidInput)?;
        let model_id = obj
            .get("id")
            .or_else(|| obj.get("name"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(DbError::InvalidInput)?;
        seen_custom
            .entry(model_id.to_owned())
            .or_insert_with(|| item.clone());
    }
    for (model_id, item) in seen_custom {
        let encoded = serde_json::to_string(&item).map_err(|_| DbError::InvalidInput)?;
        kv.push(json!({
            "scope": "custom_models",
            "key": model_id,
            "value": encoded,
        }));
    }
    Ok(())
}
