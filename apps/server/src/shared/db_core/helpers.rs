use std::{fs, io::Read, path::Path};

use serde_json::{Map, Value};

use crate::shared::security::validate_private_path;

use super::{CHECKPOINT_SCOPE, DbError, MAX_IMPORT_ROWS};

/// Plain SHA-256 (lowercase hex) of a gateway key. Unkeyed on purpose so the
/// hash stays valid across machines and master keys.
pub(crate) fn gateway_key_hash(plaintext: &str) -> String {
    let digest = ring::digest::digest(&ring::digest::SHA256, plaintext.as_bytes());
    let mut out = String::with_capacity(64);
    for byte in digest.as_ref() {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

pub(crate) fn require_array<'a>(
    object: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a Vec<Value>, DbError> {
    let arr = object
        .get(key)
        .and_then(Value::as_array)
        .ok_or(DbError::InvalidInput)?;
    if arr.len() > MAX_IMPORT_ROWS {
        return Err(DbError::InvalidInput);
    }
    Ok(arr)
}

pub(crate) fn is_monitoring_kv_row(value: &Value) -> bool {
    value
        .get("scope")
        .and_then(Value::as_str)
        .is_some_and(|scope| scope == CHECKPOINT_SCOPE)
}

pub(crate) fn req_str<'a>(obj: &'a Map<String, Value>, key: &str) -> Result<&'a str, DbError> {
    obj.get(key)
        .and_then(Value::as_str)
        .ok_or(DbError::InvalidInput)
}

pub(crate) fn opt_str(obj: &Map<String, Value>, key: &str) -> Result<Option<String>, DbError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        _ => Err(DbError::InvalidInput),
    }
}

pub(crate) fn bool_int(obj: &Map<String, Value>, key: &str, default: bool) -> i64 {
    let value = match obj.get(key) {
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_i64().unwrap_or(0) != 0,
        _ => default,
    };
    if value { 1 } else { 0 }
}

pub(crate) async fn table_row_count<'e, E: sqlx::SqliteExecutor<'e>>(
    executor: E,
    table: &str,
) -> Result<i64, DbError> {
    let sql = match table {
        "settings" => "SELECT COUNT(*) FROM settings",
        "providerConnections" => "SELECT COUNT(*) FROM providerConnections",
        "providerNodes" => "SELECT COUNT(*) FROM providerNodes",
        "proxyPools" => "SELECT COUNT(*) FROM proxyPools",
        "apiKeys" => "SELECT COUNT(*) FROM apiKeys",
        "combos" => "SELECT COUNT(*) FROM combos",
        "kv" => "SELECT COUNT(*) FROM kv",
        "usageHistory" => "SELECT COUNT(*) FROM usageHistory",
        "usageDaily" => "SELECT COUNT(*) FROM usageDaily",
        "requestDetails" => "SELECT COUNT(*) FROM requestDetails",
        _ => return Err(DbError::InvalidInput),
    };
    Ok(sqlx::query_scalar(sql).fetch_one(executor).await?)
}

pub(crate) async fn fetch_json_rows<F>(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    sql: &'static str,
    map_row: F,
) -> Result<Vec<Value>, DbError>
where
    F: Fn(&sqlx::sqlite::SqliteRow) -> Result<Value, DbError>,
{
    let rows = sqlx::query(sql).fetch_all(&mut **tx).await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        out.push(map_row(&row)?);
    }
    Ok(out)
}

pub(crate) fn read_bounded_private_source(path: &Path, max_bytes: u64) -> Result<Vec<u8>, DbError> {
    validate_private_path(path)?;
    let mut options = fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options.open(path).map_err(|_| DbError::Io)?;
    let meta = file.metadata().map_err(|_| DbError::Io)?;
    if !meta.is_file() || meta.len() > max_bytes {
        return Err(DbError::InvalidInput);
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(max_bytes + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| DbError::Io)?;
    if bytes.len() as u64 > max_bytes {
        return Err(DbError::InvalidInput);
    }
    Ok(bytes)
}

pub(crate) fn pack_data_excluding(
    obj: &Map<String, Value>,
    excluded: &[&str],
) -> Map<String, Value> {
    let mut data = Map::new();
    for (key, value) in obj {
        if !excluded.contains(&key.as_str()) {
            data.insert(key.clone(), value.clone());
        }
    }
    data
}

pub(crate) fn non_empty_trimmed_str(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned)
}
