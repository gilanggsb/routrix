use axum::{
    Json,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
    response::{IntoResponse, Response},
};
use serde_json::{Value, json};

use crate::shared::{
    db_core::SCHEMA_VERSION,
    http::{
        ApiError, BACKUP_PASSPHRASE_HEADER, MAX_DATABASE_IMPORT_BYTES, ProductionState,
        authenticate_production, authorize_mutation, clear_cookie_on_denied, map_db_error,
        reauth_header_gate, request_json, request_json_limited,
    },
    security::{
        MAX_PASSPHRASE_BYTES, SecurityError, is_bundle_v2, passphrase_is_acceptable, unwrap_bundle,
        wrap_bundle,
    },
};

/// Reads the backup passphrase header (URL-encoded UTF-8, exactly one value).
fn backup_passphrase(headers: &HeaderMap) -> Result<String, ApiError> {
    let mut values = headers.get_all(BACKUP_PASSPHRASE_HEADER).iter();
    let (Some(value), None) = (values.next(), values.next()) else {
        return Err(ApiError::PassphraseRequired);
    };
    let bytes = value.as_bytes();
    if bytes.len() > MAX_PASSPHRASE_BYTES * 3 {
        return Err(ApiError::PassphraseRequired);
    }
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let pair = bytes
                .get(index + 1..index + 3)
                .ok_or(ApiError::InvalidInput)?;
            let hex = std::str::from_utf8(pair).map_err(|_| ApiError::InvalidInput)?;
            decoded.push(u8::from_str_radix(hex, 16).map_err(|_| ApiError::InvalidInput)?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    let passphrase = String::from_utf8(decoded).map_err(|_| ApiError::InvalidInput)?;
    if !passphrase_is_acceptable(&passphrase) {
        return Err(ApiError::PassphraseRequired);
    }
    Ok(passphrase)
}

/// A backup the import route would reject as too large is not a usable backup.
fn ensure_restorable_size(envelope: &Value) -> Result<(), ApiError> {
    let size = serde_json::to_vec(envelope)
        .map_err(|_| ApiError::Internal)?
        .len();
    if size > MAX_DATABASE_IMPORT_BYTES {
        return Err(ApiError::BackupTooLarge);
    }
    Ok(())
}

fn bundle_summary(bundle: &Value) -> Value {
    let mut summary = serde_json::Map::new();
    for key in [
        "providerConnections",
        "providerNodes",
        "proxyPools",
        "apiKeys",
        "combos",
        "requestDetails",
    ] {
        let count = bundle
            .get(key)
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        summary.insert(key.to_owned(), json!(count));
    }
    Value::Object(summary)
}

pub(crate) async fn health_route() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

pub(crate) async fn require_login_route(State(state): State<ProductionState>) -> Response {
    // The login page shows the default password as a hint, so this is true only
    // for the public default, not for a generated password that must change.
    let generated = state
        .optional_config()
        .is_some_and(|config| config.password_change_required());
    let default_password = !generated && state.is_default_password().unwrap_or(false);
    (
        StatusCode::OK,
        Json(json!({
            "requireLogin": true,
            "defaultPassword": default_password,
        })),
    )
        .into_response()
}

pub(crate) async fn settings_get_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.get_settings_projected().await {
        Ok(projected) => (StatusCode::OK, Json(projected)).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

pub(crate) async fn settings_patch_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let value = request_json(request).await?;
        let object = value.as_object().ok_or(ApiError::InvalidInput)?;
        if let Err(error) = crate::features::privacy::policy::validate_settings_patch_detail(object)
        {
            // Names the rule id and a fixed reason, never keyword or regex text.
            return Ok((
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({
                    "error": "invalid privacy policy",
                    "ruleId": error.rule_id,
                    "field": error.field,
                    "reason": error.reason,
                })),
            )
                .into_response());
        }
        crate::features::settings::repo::validate_monitoring_settings_patch(object)
            .map_err(map_db_error)?;
        let projected = if let Some(coordinator) = state.monitoring_persistence.as_ref()
            && (object.contains_key("monitoringFlushIntervalMinutes")
                || object.contains_key("monitoringRecentRetentionHours"))
        {
            coordinator
                .reconfigure(object.clone())
                .await
                .map_err(|error| match error {
                    crate::features::monitoring::persistence::PersistenceError::Database(error) => {
                        map_db_error(error)
                    }
                    _ => ApiError::Unavailable,
                })?
        } else {
            db.patch_settings(object).await.map_err(map_db_error)?
        };
        state.invalidate_privacy_policy();
        Ok::<Response, ApiError>((StatusCode::OK, Json(projected)).into_response())
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn database_export_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    let authenticated = match authenticate_production(&state, &headers) {
        Ok(authenticated) => authenticated,
        Err(error) => return clear_cookie_on_denied(&state, &headers, error),
    };
    if let Err(error) = reauth_header_gate(&state, &authenticated, &headers).await {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let passphrase = backup_passphrase(&headers)?;
        let bundle = db
            .export_database_portable(keys.as_ref())
            .await
            .map_err(map_db_error)?;
        let summary = bundle_summary(&bundle);
        let permit = state
            .blocking
            .clone()
            .try_acquire_owned()
            .map_err(|_| ApiError::Limited)?;
        let envelope = tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let plaintext = serde_json::to_vec(&bundle).map_err(|_| SecurityError::InvalidInput)?;
            wrap_bundle(&passphrase, &plaintext, SCHEMA_VERSION, summary)
        })
        .await
        .map_err(|_| ApiError::Unavailable)?
        .map_err(|_| ApiError::Internal)?;
        ensure_restorable_size(&envelope)?;
        Ok::<Response, ApiError>(
            (
                StatusCode::OK,
                [(header::CACHE_CONTROL, "no-store")],
                Json(envelope),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn database_import_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let authenticated = match authorize_mutation(&state, &headers) {
        Ok(authenticated) => authenticated,
        Err(error) => return error.into_response(),
    };
    if let Err(error) = reauth_header_gate(&state, &authenticated, &headers).await {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let payload = request_json_limited(request, MAX_DATABASE_IMPORT_BYTES)
            .await
            .map_err(|error| {
                if error == ApiError::TooLarge {
                    ApiError::BackupTooLarge
                } else {
                    error
                }
            })?;
        if is_bundle_v2(&payload) {
            // Open the envelope first: a wrong passphrase must fail before the DB is touched.
            let passphrase = backup_passphrase(&headers)?;
            let permit = state
                .blocking
                .clone()
                .try_acquire_owned()
                .map_err(|_| ApiError::Limited)?;
            let plaintext = tokio::task::spawn_blocking(move || {
                let _permit = permit;
                unwrap_bundle(&passphrase, &payload)
            })
            .await
            .map_err(|_| ApiError::Unavailable)?
            .map_err(|error| match error {
                SecurityError::InvalidInput => ApiError::InvalidInput,
                _ => ApiError::PassphraseInvalid,
            })?;
            let inner: Value =
                serde_json::from_slice(&plaintext).map_err(|_| ApiError::PassphraseInvalid)?;
            if let Some(coordinator) = state.monitoring_persistence.as_ref() {
                coordinator
                    .import(keys.clone(), inner, true)
                    .await
                    .map_err(|error| match error {
                        crate::features::monitoring::persistence::PersistenceError::Database(
                            error,
                        ) => map_db_error(error),
                        _ => ApiError::Unavailable,
                    })?;
            } else {
                db.import_database_portable(keys.as_ref(), &inner)
                    .await
                    .map_err(map_db_error)?;
            }
        } else if let Some(coordinator) = state.monitoring_persistence.as_ref() {
            if let Some(settings) = payload.get("settings").and_then(Value::as_object) {
                crate::features::settings::repo::validate_monitoring_settings_patch(settings)
                    .map_err(map_db_error)?;
            }
            coordinator
                .import(keys.clone(), payload, false)
                .await
                .map_err(|error| match error {
                    crate::features::monitoring::persistence::PersistenceError::Database(error) => {
                        map_db_error(error)
                    }
                    _ => ApiError::Unavailable,
                })?;
        } else {
            db.import_database(keys.as_ref(), &payload)
                .await
                .map_err(map_db_error)?;
        }
        state.invalidate_privacy_policy();
        state.invalidate_known_credentials();
        state.live_usage.notify_update();
        Ok::<Response, ApiError>((StatusCode::OK, Json(json!({"imported": true}))).into_response())
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_refuses_envelopes_the_import_limit_would_reject() {
        let fits = json!({"ciphertext": "a".repeat(MAX_DATABASE_IMPORT_BYTES - 64)});
        assert!(ensure_restorable_size(&fits).is_ok());
        let too_big = json!({"ciphertext": "a".repeat(MAX_DATABASE_IMPORT_BYTES)});
        assert_eq!(
            ensure_restorable_size(&too_big),
            Err(ApiError::BackupTooLarge)
        );
    }
}
