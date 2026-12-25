use std::path::PathBuf;

use axum::{body::to_bytes, extract::Request};
use ring::rand::SystemRandom;
use serde_json::{Map, Value};

use crate::shared::alloc::release_free_memory_blocking;
use crate::shared::http::{ApiError, MAX_LOGIN_BODY_BYTES, ProductionState, require_json};

use super::{AuthConfig, AuthError, MAX_SECRET_BYTES, config_codec::validate_new_password};

pub(super) struct ChangePasswordInput {
    pub(super) current_password: Vec<u8>,
    pub(super) new_password: Vec<u8>,
}

async fn read_limited_json_object(
    request: Request,
) -> Result<(Vec<String>, Map<String, Value>), ApiError> {
    require_json(request.headers())?;
    let bytes = to_bytes(request.into_body(), MAX_LOGIN_BODY_BYTES)
        .await
        .map_err(|_| ApiError::TooLarge)?;
    let keys = top_level_json_object_keys(&bytes)?;
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| ApiError::InvalidInput)?;
    let object = value.as_object().cloned().ok_or(ApiError::InvalidInput)?;
    Ok((keys, object))
}

fn extract_bounded_secret(object: &Map<String, Value>, key: &str) -> Result<Vec<u8>, ApiError> {
    let secret = object
        .get(key)
        .and_then(Value::as_str)
        .ok_or(ApiError::InvalidInput)?
        .as_bytes()
        .to_vec();
    if secret.is_empty() || secret.len() > MAX_SECRET_BYTES {
        return Err(ApiError::InvalidInput);
    }
    Ok(secret)
}

pub(super) async fn read_password_limited(request: Request) -> Result<Vec<u8>, ApiError> {
    let (keys, object) = read_limited_json_object(request).await?;
    if keys.as_slice() != ["password"] {
        return Err(ApiError::InvalidInput);
    }
    extract_bounded_secret(&object, "password")
}

pub(super) async fn read_change_password_limited(
    request: Request,
) -> Result<ChangePasswordInput, ApiError> {
    let (keys, object) = read_limited_json_object(request).await?;
    let valid_keys = matches!(
        keys.iter()
            .map(String::as_str)
            .collect::<Vec<_>>()
            .as_slice(),
        ["currentPassword", "newPassword"] | ["newPassword", "currentPassword"]
    );
    if !valid_keys {
        return Err(ApiError::InvalidInput);
    }
    let current_password = extract_bounded_secret(&object, "currentPassword")?;
    let new_password = extract_bounded_secret(&object, "newPassword")?;
    validate_new_password(&new_password, true).map_err(|_| ApiError::InvalidInput)?;
    Ok(ChangePasswordInput {
        current_password,
        new_password,
    })
}

fn skip_ascii_ws(bytes: &[u8], cursor: &mut usize) {
    while bytes.get(*cursor).is_some_and(u8::is_ascii_whitespace) {
        *cursor += 1;
    }
}

fn scan_json_object_key(bytes: &[u8], cursor: &mut usize) -> Result<String, ApiError> {
    if bytes.get(*cursor) != Some(&b'"') {
        return Err(ApiError::InvalidInput);
    }
    let key_start = *cursor;
    *cursor += 1;
    let mut escaped = false;
    while let Some(byte) = bytes.get(*cursor) {
        *cursor += 1;
        if escaped {
            escaped = false;
        } else if *byte == b'\\' {
            escaped = true;
        } else if *byte == b'"' {
            break;
        }
    }
    serde_json::from_slice::<String>(&bytes[key_start..*cursor]).map_err(|_| ApiError::InvalidInput)
}

fn top_level_json_object_keys(bytes: &[u8]) -> Result<Vec<String>, ApiError> {
    let mut keys = Vec::new();
    let mut cursor = bytes
        .iter()
        .position(|byte| !byte.is_ascii_whitespace())
        .ok_or(ApiError::InvalidInput)?;
    if bytes.get(cursor) != Some(&b'{') {
        return Err(ApiError::InvalidInput);
    }
    cursor += 1;
    loop {
        skip_ascii_ws(bytes, &mut cursor);
        if bytes.get(cursor) == Some(&b'}') {
            return Ok(keys);
        }
        keys.push(scan_json_object_key(bytes, &mut cursor)?);
        skip_ascii_ws(bytes, &mut cursor);
        if bytes.get(cursor) != Some(&b':') {
            return Err(ApiError::InvalidInput);
        }
        cursor += 1;
        let mut values =
            serde_json::Deserializer::from_slice(&bytes[cursor..]).into_iter::<Value>();
        values
            .next()
            .transpose()
            .map_err(|_| ApiError::InvalidInput)?
            .ok_or(ApiError::InvalidInput)?;
        cursor += values.byte_offset();
        skip_ascii_ws(bytes, &mut cursor);
        match bytes.get(cursor) {
            Some(b',') => cursor += 1,
            Some(b'}') => return Ok(keys),
            _ => return Err(ApiError::InvalidInput),
        }
    }
}

pub(super) async fn verify_password_bounded(
    state: &ProductionState,
    candidate: Vec<u8>,
) -> Result<(), ApiError> {
    let permit = state
        .blocking
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError::Limited)?;
    let config = state.config()?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let verified = config.verify_password(&candidate);
        release_free_memory_blocking();
        verified
    })
    .await
    .map_err(|_| ApiError::Unavailable)?
    .map_err(|_| ApiError::Denied)
}

pub(super) async fn change_password_bounded(
    state: &ProductionState,
    auth_path: PathBuf,
    new_password: Vec<u8>,
) -> Result<AuthConfig, ApiError> {
    let permit = state
        .blocking
        .clone()
        .try_acquire_owned()
        .map_err(|_| ApiError::Limited)?;
    let live = state.config()?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let changed = AuthConfig::change_password(&auth_path, &new_password, &SystemRandom::new());
        release_free_memory_blocking();
        changed
    })
    .await
    .map_err(|_| ApiError::Unavailable)?
    .map(|updated| updated.with_session_key_from(&live))
    .map_err(|error| match error {
        AuthError::InvalidSecret => ApiError::InvalidInput,
        _ => ApiError::Unavailable,
    })
}

/// After a successful login with a legacy PBKDF2 password, rewrites the auth
/// file with an Argon2id hash and swaps the live config. Failures are ignored:
/// the login already succeeded and the next login retries the upgrade.
pub(super) async fn upgrade_password_hash_best_effort(state: &ProductionState, password: Vec<u8>) {
    let Ok(auth_path) = state.auth_config_path() else {
        return;
    };
    let Ok(permit) = state.blocking.clone().try_acquire_owned() else {
        return;
    };
    let Ok(live) = state.config() else {
        return;
    };
    let upgraded = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let upgraded =
            AuthConfig::upgrade_password_hash(&auth_path, &password, &SystemRandom::new());
        release_free_memory_blocking();
        upgraded
    })
    .await;
    if let Ok(Ok(config)) = upgraded {
        let config = config.with_session_key_from(&live);
        let default_password = state.is_default_password().unwrap_or(false);
        let _ = state.swap_auth_config(config, default_password);
    }
}
