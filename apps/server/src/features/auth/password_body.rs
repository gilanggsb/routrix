use axum::{body::to_bytes, extract::Request};
use serde_json::Value;

use crate::shared::http::{ApiError, MAX_LOGIN_BODY_BYTES, ProductionState, require_json};

use super::MAX_SECRET_BYTES;

pub(super) async fn read_password_limited(request: Request) -> Result<Vec<u8>, ApiError> {
    require_json(request.headers())?;
    let bytes = to_bytes(request.into_body(), MAX_LOGIN_BODY_BYTES)
        .await
        .map_err(|_| ApiError::TooLarge)?;
    let keys = top_level_json_object_keys(&bytes)?;
    if keys.as_slice() != ["password"] {
        return Err(ApiError::InvalidInput);
    }
    let value: Value = serde_json::from_slice(&bytes).map_err(|_| ApiError::InvalidInput)?;
    let password = value
        .as_object()
        .and_then(|object| object.get("password"))
        .and_then(Value::as_str)
        .ok_or(ApiError::InvalidInput)?
        .as_bytes()
        .to_vec();
    if password.is_empty() || password.len() > MAX_SECRET_BYTES {
        return Err(ApiError::InvalidInput);
    }
    Ok(password)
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
        config.verify_password(&candidate)
    })
    .await
    .map_err(|_| ApiError::Unavailable)?
    .map_err(|_| ApiError::Denied)
}
