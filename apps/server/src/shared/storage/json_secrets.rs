use serde_json::Value;

use crate::shared::{
    keys::{ExternalKeyProvider, KeyMaterial, is_encrypted_value, open_string, seal_string},
    security::REDACTED,
};

use super::{StorageError, json_preserve::seal_preserving_sensitive_json_fields};

const SENSITIVE_FIELD_NAMES: &[&str] = &[
    "apikey",
    "api_key",
    "accesstoken",
    "access_token",
    "refreshtoken",
    "refresh_token",
    "idtoken",
    "id_token",
    "sessiontoken",
    "session_token",
    "opendesigncontrolkey",
    "secretaccesskey",
    "awssecretaccesskey",
    "clientsecret",
    "client_secret",
    "privatekey",
    "private_key",
    "password",
    "token",
];

pub(super) fn is_sensitive_field(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    SENSITIVE_FIELD_NAMES.contains(&lower.as_str())
}

pub fn seal_sensitive_json_fields(
    value: &mut Value,
    key: &KeyMaterial,
) -> Result<(), StorageError> {
    match value {
        Value::Object(map) => {
            for (field, inner) in map.iter_mut() {
                if is_sensitive_field(field)
                    && let Value::String(text) = inner
                {
                    if !text.is_empty() {
                        *text = seal_string(key, text)?;
                    }
                    continue;
                }
                seal_sensitive_json_fields(inner, key)?;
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

pub fn open_sensitive_json_fields(
    value: &mut Value,
    provider: &dyn ExternalKeyProvider,
    allow_legacy_plaintext: bool,
) -> Result<bool, StorageError> {
    let mut saw_plaintext = false;
    match value {
        Value::Object(map) => {
            for (field, inner) in map.iter_mut() {
                if is_sensitive_field(field)
                    && let Value::String(text) = inner
                {
                    if !text.is_empty() {
                        let (plaintext, was_plain) =
                            open_string(provider, text, allow_legacy_plaintext)?;
                        *text = plaintext;
                        saw_plaintext |= was_plain;
                    }
                    continue;
                }
                saw_plaintext |=
                    open_sensitive_json_fields(inner, provider, allow_legacy_plaintext)?;
            }
            Ok(saw_plaintext)
        }
        Value::Array(items) => {
            for item in items {
                saw_plaintext |=
                    open_sensitive_json_fields(item, provider, allow_legacy_plaintext)?;
            }
            Ok(saw_plaintext)
        }
        _ => Ok(false),
    }
}

pub fn redact_sensitive_json_fields(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for (field, inner) in map.iter_mut() {
                if is_sensitive_field(field)
                    && let Value::String(text) = inner
                {
                    if !text.is_empty() {
                        *text = REDACTED.to_owned();
                    }
                    continue;
                }
                redact_sensitive_json_fields(inner);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(redact_sensitive_json_fields),
        _ => {}
    }
}

pub(super) fn seal_existing_sensitive_subtree(
    value: &mut Value,
    key: &KeyMaterial,
) -> Result<(), StorageError> {
    match value {
        Value::Object(map) => {
            for (field, inner) in map.iter_mut() {
                if is_sensitive_field(field)
                    && let Value::String(text) = inner
                {
                    if !text.is_empty() && !is_encrypted_value(text) {
                        *text = seal_string(key, text)?;
                    }
                    continue;
                }
                seal_existing_sensitive_subtree(inner, key)?;
            }
            Ok(())
        }
        Value::Array(items) => {
            for item in items {
                seal_existing_sensitive_subtree(item, key)?;
            }
            Ok(())
        }
        _ => Ok(()),
    }
}
