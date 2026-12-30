use serde_json::{Map, Value};

use crate::shared::{
    keys::{KeyMaterial, is_encrypted_value, seal_string},
    security::REDACTED,
};

use super::{
    StorageError,
    json_secrets::{is_sensitive_field, seal_existing_sensitive_subtree},
};

fn is_missing_or_redacted_secret(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty() || text == REDACTED,
        _ => false,
    }
}

/// Copies omitted, empty, null, or `"[REDACTED]"` sensitive fields from
/// `existing` into `next` without decrypting or modifying `existing`.
pub fn preserve_missing_sensitive_json_fields(existing: &Value, next: &mut Value) {
    let (Some(existing_map), Some(next_map)) = (existing.as_object(), next.as_object_mut()) else {
        return;
    };
    for (field, inner) in next_map.iter_mut() {
        let Some(prev) = existing_map.get(field) else {
            continue;
        };
        if is_sensitive_field(field) && is_missing_or_redacted_secret(inner) {
            copy_non_empty_secret(prev, inner);
        } else {
            preserve_missing_sensitive_json_fields(prev, inner);
        }
    }
    copy_omitted_sensitive_fields(existing_map, next_map);
}

fn copy_non_empty_secret(prev: &Value, inner: &mut Value) {
    match prev {
        Value::String(text) if !text.is_empty() => *inner = prev.clone(),
        Value::Object(_) | Value::Array(_) if inner.is_null() => *inner = prev.clone(),
        _ => {}
    }
}

fn copy_omitted_sensitive_fields(
    existing_map: &Map<String, Value>,
    next_map: &mut Map<String, Value>,
) {
    for (field, prev) in existing_map {
        if next_map.contains_key(field) || !is_sensitive_field(field) {
            continue;
        }
        match prev {
            Value::String(text) if !text.is_empty() => {
                next_map.insert(field.clone(), prev.clone());
            }
            Value::Object(_) | Value::Array(_) => {
                next_map.insert(field.clone(), prev.clone());
            }
            _ => {}
        }
    }
}

/// Seals newly supplied plaintext sensitive fields in `next` with `key` while
/// preserving existing sealed ciphertext from `existing` when a sensitive field
/// is omitted, empty, `null`, or `"[REDACTED]"`.
pub fn seal_preserving_sensitive_json_fields(
    existing: Option<&Value>,
    next: &mut Value,
    key: &KeyMaterial,
) -> Result<(), StorageError> {
    match next {
        Value::Object(next_map) => {
            let existing_map = existing.and_then(Value::as_object);
            for (field, inner) in next_map.iter_mut() {
                let prev = existing_map.and_then(|map| map.get(field));
                seal_object_entry(field, prev, inner, key)?;
            }
            if let Some(emap) = existing_map {
                carry_omitted_sealed_fields(emap, next_map, key)?;
            }
            Ok(())
        }
        Value::Array(items) => {
            for item in items {
                seal_preserving_sensitive_json_fields(None, item, key)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}

fn seal_object_entry(
    field: &str,
    prev: Option<&Value>,
    inner: &mut Value,
    key: &KeyMaterial,
) -> Result<(), StorageError> {
    if !is_sensitive_field(field) {
        return seal_preserving_sensitive_json_fields(prev, inner, key);
    }
    if is_missing_or_redacted_secret(inner) {
        return restore_or_reject_missing_secret(prev, inner, key);
    }
    if let Value::String(text) = inner {
        *text = seal_string(key, text)?;
        return Ok(());
    }
    seal_preserving_sensitive_json_fields(prev, inner, key)
}

fn restore_or_reject_missing_secret(
    prev: Option<&Value>,
    inner: &mut Value,
    key: &KeyMaterial,
) -> Result<(), StorageError> {
    match prev {
        Some(Value::String(prev_text)) if !prev_text.is_empty() => {
            *inner = Value::String(preserve_or_seal_str(prev_text, key)?);
            Ok(())
        }
        Some(prev_val @ (Value::Object(_) | Value::Array(_))) if inner.is_null() => {
            let mut cloned = prev_val.clone();
            seal_existing_sensitive_subtree(&mut cloned, key)?;
            *inner = cloned;
            Ok(())
        }
        _ if matches!(inner, Value::String(s) if s == REDACTED) => Err(StorageError::InvalidInput),
        _ => Ok(()),
    }
}

fn carry_omitted_sealed_fields(
    existing_map: &Map<String, Value>,
    next_map: &mut Map<String, Value>,
    key: &KeyMaterial,
) -> Result<(), StorageError> {
    for (field, prev) in existing_map {
        if next_map.contains_key(field) || !is_sensitive_field(field) {
            continue;
        }
        match prev {
            Value::String(prev_text) if !prev_text.is_empty() => {
                next_map.insert(
                    field.clone(),
                    Value::String(preserve_or_seal_str(prev_text, key)?),
                );
            }
            Value::Object(_) | Value::Array(_) => {
                let mut cloned = prev.clone();
                seal_existing_sensitive_subtree(&mut cloned, key)?;
                next_map.insert(field.clone(), cloned);
            }
            _ => {}
        }
    }
    Ok(())
}

fn preserve_or_seal_str(text: &str, key: &KeyMaterial) -> Result<String, StorageError> {
    if is_encrypted_value(text) {
        Ok(text.to_owned())
    } else {
        Ok(seal_string(key, text)?)
    }
}

pub fn project_settings_json(raw: Option<&str>) -> Result<Value, StorageError> {
    let mut object = match raw {
        Some(text) if !text.trim().is_empty() => {
            match serde_json::from_str::<Value>(text)
                .map_err(|_| StorageError::UnsupportedFormat)?
            {
                Value::Object(map) => map,
                _ => return Err(StorageError::UnsupportedFormat),
            }
        }
        _ => Map::new(),
    };
    let configured = object
        .remove("mitmSudoEncrypted")
        .and_then(|value| match value {
            Value::String(s) => Some(!s.is_empty()),
            _ => None,
        })
        .unwrap_or(false);
    object.remove("password");
    object.remove("oidcClientSecret");
    object.insert("mitmSudoConfigured".to_owned(), Value::Bool(configured));
    object
        .entry("monitoringFlushIntervalMinutes".to_owned())
        .or_insert_with(|| Value::from(5));
    object
        .entry("monitoringRecentRetentionHours".to_owned())
        .or_insert_with(|| Value::from(24));
    object
        .entry("chatUsageAccess".to_owned())
        .or_insert(Value::Bool(false));
    object
        .entry("chatPrivacyAccess".to_owned())
        .or_insert(Value::Bool(false));
    Ok(Value::Object(object))
}
