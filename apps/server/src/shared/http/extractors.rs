use axum::{
    body::to_bytes,
    extract::Request,
    http::{HeaderMap, header::CONTENT_TYPE},
};
use serde_json::{Map, Value};

use crate::shared::{
    db_core::DbError, keys::KeyError, outbound::OutboundError, storage::StorageError,
};

use super::{ApiError, MAX_BODY_BYTES, MAX_GATEWAY_BODY_BYTES, monitoring::IngressMetadata};

pub(crate) fn require_json(headers: &HeaderMap) -> Result<(), ApiError> {
    let content_type = headers
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .ok_or(ApiError::InvalidInput)?;
    if content_type
        .split(';')
        .next()
        .is_none_or(|media_type| media_type.trim() != "application/json")
    {
        return Err(ApiError::InvalidInput);
    }
    Ok(())
}

pub(crate) async fn request_json_limited(
    request: Request,
    max_bytes: usize,
) -> Result<Value, ApiError> {
    require_json(request.headers())?;
    let bytes = to_bytes(request.into_body(), max_bytes)
        .await
        .map_err(|error| {
            if error.into_inner().is::<http_body_util::LengthLimitError>() {
                ApiError::TooLarge
            } else {
                ApiError::InvalidInput
            }
        })?;
    serde_json::from_slice(&bytes).map_err(|_| ApiError::InvalidInput)
}

pub(crate) async fn request_json(request: Request) -> Result<Value, ApiError> {
    request_json_limited(request, MAX_BODY_BYTES).await
}

/// Reads a gateway inference body up to [`MAX_GATEWAY_BODY_BYTES`]. A body over
/// the limit answers `413` so clients can tell it apart from malformed JSON.
pub(crate) async fn gateway_request_json(
    request: Request,
) -> Result<(Value, IngressMetadata), ApiError> {
    require_json(request.headers())?;
    let received_at = std::time::Instant::now();
    let (parts, body) = request.into_parts();
    let bytes = bounded_gateway_body(body).await?;
    let value = serde_json::from_slice(&bytes).map_err(|_| ApiError::InvalidInput)?;
    Ok((
        value,
        IngressMetadata::from_headers(&parts.headers, bytes.len(), received_at),
    ))
}

/// Collects a gateway inference body up to [`MAX_GATEWAY_BODY_BYTES`].
pub(crate) async fn gateway_body_bytes(request: Request) -> Result<bytes::Bytes, ApiError> {
    bounded_gateway_body(request.into_body()).await
}

async fn bounded_gateway_body(body: axum::body::Body) -> Result<bytes::Bytes, ApiError> {
    to_bytes(body, MAX_GATEWAY_BODY_BYTES)
        .await
        .map_err(|error| {
            if error.into_inner().is::<http_body_util::LengthLimitError>() {
                ApiError::TooLarge
            } else {
                ApiError::InvalidInput
            }
        })
}

pub(crate) async fn optional_request_json(request: Request) -> Result<Option<Value>, ApiError> {
    let has_content_type = request.headers().contains_key(CONTENT_TYPE);
    let has_json_header = has_content_type && require_json(request.headers()).is_ok();
    if has_content_type && !has_json_header {
        return Err(ApiError::InvalidInput);
    }
    let bytes = to_bytes(request.into_body(), MAX_BODY_BYTES)
        .await
        .map_err(|_| ApiError::InvalidInput)?;
    if bytes.iter().all(|b| b.is_ascii_whitespace()) {
        return Ok(None);
    }
    if !has_json_header {
        return Err(ApiError::InvalidInput);
    }
    serde_json::from_slice(&bytes)
        .map(Some)
        .map_err(|_| ApiError::InvalidInput)
}

pub(crate) fn req_json_str<'a>(
    object: &'a Map<String, Value>,
    key: &str,
) -> Result<&'a str, ApiError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or(ApiError::InvalidInput)
}

pub(crate) fn opt_json_non_empty_str<'a>(
    object: &'a Map<String, Value>,
    key: &str,
) -> Result<Option<&'a str>, ApiError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) => {
            let trimmed = value.trim();
            if trimmed.is_empty() {
                Err(ApiError::InvalidInput)
            } else {
                Ok(Some(trimmed))
            }
        }
        Some(_) => Err(ApiError::InvalidInput),
    }
}

pub(crate) fn headers_to_json(headers: &HeaderMap) -> Value {
    let mut map = Map::new();
    for (name, value) in headers {
        if let Ok(text) = value.to_str() {
            map.insert(name.as_str().to_owned(), Value::String(text.to_owned()));
        }
    }
    Value::Object(map)
}

pub(crate) fn map_db_error(error: DbError) -> ApiError {
    match error {
        DbError::InvalidInput | DbError::UnsupportedVersion => ApiError::InvalidInput,
        DbError::Key(KeyError::MissingKey) => ApiError::Unavailable,
        DbError::Key(_) => ApiError::InvalidInput,
        DbError::Storage(storage_error) => match storage_error {
            StorageError::InvalidInput
            | StorageError::UnsupportedFormat
            | StorageError::AuthenticationFailed => ApiError::InvalidInput,
            StorageError::MissingKey | StorageError::Io | StorageError::DurabilityUncertain => {
                ApiError::Unavailable
            }
        },
        DbError::Permission | DbError::Sqlx | DbError::Io => ApiError::Unavailable,
        DbError::Internal => ApiError::Internal,
    }
}

/// For URLs an admin typed: a host that does not resolve is named as the problem.
pub(crate) fn map_url_check_error(error: OutboundError) -> ApiError {
    match error {
        OutboundError::DnsFailed => ApiError::HostNotFound,
        other => map_outbound_error(other),
    }
}

pub(crate) fn map_outbound_error(error: OutboundError) -> ApiError {
    match error {
        OutboundError::UnsafeUrl => ApiError::InvalidInput,
        OutboundError::Timeout => ApiError::GatewayTimeout,
        OutboundError::DnsFailed
        | OutboundError::ConnectFailed
        | OutboundError::TlsFailed
        | OutboundError::ResponseTooLarge
        | OutboundError::HttpFailed => ApiError::BadGateway,
    }
}
