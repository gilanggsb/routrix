use std::sync::Arc;

use axum::{
    http::{
        HeaderMap, HeaderValue,
        header::{AUTHORIZATION, COOKIE, ORIGIN, SET_COOKIE},
    },
    response::{IntoResponse, Response},
};

use crate::{
    features::auth::AuthConfig,
    shared::{
        db_core::{ApiKeyAccessRecord, Database},
        keys::ExternalKeyProvider,
    },
};

use super::{ApiError, Authenticated, CSRF_HEADER, ProductionState, SEC_FETCH_SITE, map_db_error};

pub(crate) fn exact_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<&'a str, ApiError> {
    let mut values = headers.get_all(name).iter();
    let value = values.next().ok_or(ApiError::Denied)?;
    if values.next().is_some() {
        return Err(ApiError::Denied);
    }
    value.to_str().map_err(|_| ApiError::Denied)
}

pub(crate) fn validate_origin(config: &AuthConfig, headers: &HeaderMap) -> Result<(), ApiError> {
    let origin = exact_header(headers, ORIGIN.as_str())?;
    if origin == "null" || origin != config.canonical_origin() {
        return Err(ApiError::Denied);
    }
    if exact_header(headers, SEC_FETCH_SITE)? != "same-origin" {
        return Err(ApiError::Denied);
    }
    Ok(())
}

pub(crate) fn cookie_headers(headers: &HeaderMap) -> Vec<&[u8]> {
    headers
        .get_all(COOKIE)
        .iter()
        .map(HeaderValue::as_bytes)
        .collect()
}

pub(crate) fn authenticate_production_allowing_default(
    state: &ProductionState,
    headers: &HeaderMap,
) -> Result<Authenticated, ApiError> {
    let config = state.config()?;
    let cookies = cookie_headers(headers);
    let token = config
        .parse_session_cookie_headers(&cookies)
        .map_err(|_| ApiError::Denied)?
        .ok_or(ApiError::Denied)?;
    let claims = config
        .session_codec()
        .verify(&token, state.clock.now())
        .map_err(|_| ApiError::Denied)?;
    let active = state.active.lock().map_err(|_| ApiError::Unavailable)?;
    if active.get(&claims.id()).copied() != Some(claims.expires_at()) {
        return Err(ApiError::Denied);
    }
    Ok(Authenticated { claims })
}

pub(crate) fn authenticate_production(
    state: &ProductionState,
    headers: &HeaderMap,
) -> Result<Authenticated, ApiError> {
    let authenticated = authenticate_production_allowing_default(state, headers)?;
    if state.is_default_password()? {
        return Err(ApiError::PasswordChangeRequired);
    }
    Ok(authenticated)
}

pub(crate) fn clear_both_auth_cookies(config: &AuthConfig, headers: &mut HeaderMap) {
    if let Ok(value) = HeaderValue::from_str(&config.clear_session_cookie()) {
        headers.append(SET_COOKIE, value);
    }
    if let Ok(value) = HeaderValue::from_str(&config.clear_refresh_cookie()) {
        headers.append(SET_COOKIE, value);
    }
}

pub(crate) fn clear_all_cookies_on_denied(
    state: &ProductionState,
    headers: &HeaderMap,
    error: ApiError,
) -> Response {
    let mut response = error.into_response();
    if !headers
        .get_all(COOKIE)
        .iter()
        .collect::<Vec<_>>()
        .is_empty()
    {
        if let Some(config) = state.optional_config() {
            clear_both_auth_cookies(&config, response.headers_mut());
        }
    }
    response
}

pub(crate) fn clear_cookie_on_denied(
    state: &ProductionState,
    headers: &HeaderMap,
    error: ApiError,
) -> Response {
    let mut response = error.into_response();
    if error != ApiError::PasswordChangeRequired
        && !headers
            .get_all(COOKIE)
            .iter()
            .collect::<Vec<_>>()
            .is_empty()
    {
        if let Some(config) = state.optional_config() {
            if let Ok(value) = HeaderValue::from_str(&config.clear_session_cookie()) {
                response.headers_mut().append(SET_COOKIE, value);
            }
        }
    }
    response
}

pub(crate) fn authorize_authenticated_mutation(
    config: &AuthConfig,
    authenticated: &Authenticated,
    headers: &HeaderMap,
) -> Result<(), ApiError> {
    validate_origin(config, headers)?;
    let csrf = exact_header(headers, CSRF_HEADER)?;
    config
        .verify_csrf_token(&authenticated.claims, csrf)
        .map_err(|_| ApiError::Denied)
}

pub(crate) fn authorize_mutation(
    state: &ProductionState,
    headers: &HeaderMap,
) -> Result<Authenticated, ApiError> {
    let config = state.config()?;
    let authenticated = authenticate_production(state, headers)?;
    authorize_authenticated_mutation(&config, &authenticated, headers)?;
    Ok(authenticated)
}

pub(crate) async fn authenticate_v1_api_key(
    state: &ProductionState,
    headers: &HeaderMap,
) -> Result<
    (
        Arc<Database>,
        Arc<dyn ExternalKeyProvider>,
        ApiKeyAccessRecord,
    ),
    ApiError,
> {
    let raw_key = extract_v1_api_key(headers)?;
    let (db, keys) = state.persistence()?;
    let record = db
        .resolve_api_key_for_request(keys.as_ref(), raw_key)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::Denied)?;
    Ok((db, keys, record))
}

fn extract_v1_api_key(headers: &HeaderMap) -> Result<&str, ApiError> {
    let auth_values: Vec<&HeaderValue> = headers.get_all(AUTHORIZATION).iter().collect();
    let x_api_values: Vec<&HeaderValue> = headers.get_all("x-api-key").iter().collect();

    match (auth_values.as_slice(), x_api_values.as_slice()) {
        ([auth], []) => {
            let text = auth.to_str().map_err(|_| ApiError::Denied)?;
            let mut parts = text.splitn(2, ' ');
            let scheme = parts.next().unwrap_or("");
            let token = parts.next().unwrap_or("").trim();
            if !scheme.eq_ignore_ascii_case("bearer") || token.is_empty() {
                return Err(ApiError::Denied);
            }
            Ok(token)
        }
        ([], [key]) => {
            let text = key.to_str().map_err(|_| ApiError::Denied)?.trim();
            if text.is_empty() {
                return Err(ApiError::Denied);
            }
            Ok(text)
        }
        _ => Err(ApiError::Denied),
    }
}
