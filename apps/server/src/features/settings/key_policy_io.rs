//! Export and import helpers for `apiKeys.privacyPolicy`.

use serde_json::{Map, Value};

use crate::{features::privacy::key_override::validate_key_override, shared::db_core::DbError};

/// Import check: the field is absent or null (global policy), or a valid override.
pub(super) fn validate_key_policy(row: &Map<String, Value>) -> Result<(), DbError> {
    match row.get("privacyPolicy") {
        None | Some(Value::Null) => Ok(()),
        Some(value) => validate_key_override(value).map_err(|_| DbError::InvalidInput),
    }
}

/// Text to store in the column. `None` is NULL.
pub(super) fn key_policy_text(row: &Map<String, Value>) -> Result<Option<String>, DbError> {
    match row.get("privacyPolicy") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => serde_json::to_string(value)
            .map(Some)
            .map_err(|_| DbError::InvalidInput),
    }
}

/// Export value for the stored text. A bad stored value exports as null.
pub(super) fn key_policy_value(stored: Option<String>) -> Value {
    stored
        .and_then(|text| serde_json::from_str::<Value>(&text).ok())
        .filter(Value::is_object)
        .unwrap_or(Value::Null)
}
