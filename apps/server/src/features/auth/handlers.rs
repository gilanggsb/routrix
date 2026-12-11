use std::net::SocketAddr;

use axum::{
    Json,
    extract::{ConnectInfo, FromRequestParts, Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header::SET_COOKIE},
    response::{IntoResponse, Response},
};
use serde_json::json;

use crate::shared::http::{
    ApiError, ProductionState, RefreshEntry, authenticate_production,
    authorize_authenticated_mutation, clear_all_cookies_on_denied, clear_both_auth_cookies,
    clear_cookie_on_denied, cookie_headers, validate_origin,
};

use super::{
    AuthConfig, CsrfToken,
    password_body::{read_password_limited, verify_password_bounded},
};

fn revoke_family(state: &ProductionState, family_id: [u8; 16]) {
    let Ok(mut active) = state.active.lock() else {
        return;
    };
    let Ok(mut refresh_state) = state.refresh_state.lock() else {
        return;
    };
    refresh_state
        .active_refresh
        .retain(|_, entry| entry.family_id != family_id);
    let session_ids: Vec<[u8; 16]> = refresh_state
        .session_families
        .iter()
        .filter_map(|(sid, fid)| (*fid == family_id).then_some(*sid))
        .collect();
    for sid in session_ids {
        refresh_state.session_families.remove(&sid);
        active.remove(&sid);
    }
}

fn issue_session_pair(
    state: &ProductionState,
    config: &AuthConfig,
    now: u64,
    family_id: Option<[u8; 16]>,
) -> Result<Response, ApiError> {
    let token = config
        .session_codec()
        .issue(now)
        .map_err(|_| ApiError::Unavailable)?;
    let claims = config
        .session_codec()
        .verify(&token, now)
        .map_err(|_| ApiError::Unavailable)?;
    let refresh_token = match family_id {
        Some(existing) => config.refresh_codec().issue(now, existing),
        None => config.refresh_codec().issue_new_family(now),
    }
    .map_err(|_| ApiError::Unavailable)?;
    let refresh_claims = config
        .refresh_codec()
        .verify(&refresh_token, now)
        .map_err(|_| ApiError::Unavailable)?;

    let session_cookie =
        HeaderValue::from_str(&config.session_cookie(&token)).map_err(|_| ApiError::Unavailable)?;
    let refresh_cookie = HeaderValue::from_str(&config.refresh_cookie(&refresh_token))
        .map_err(|_| ApiError::Unavailable)?;

    {
        let mut active = state.active.lock().map_err(|_| ApiError::Unavailable)?;
        let mut refresh_state = state
            .refresh_state
            .lock()
            .map_err(|_| ApiError::Unavailable)?;
        active.insert(claims.id(), claims.expires_at());
        refresh_state
            .session_families
            .insert(claims.id(), refresh_claims.family_id());
        refresh_state.active_refresh.insert(
            refresh_claims.id(),
            RefreshEntry {
                family_id: refresh_claims.family_id(),
                expires_at: refresh_claims.expires_at(),
            },
        );
    }

    let mut response = (StatusCode::OK, Json(json!({"authenticated": true}))).into_response();
    response.headers_mut().append(SET_COOKIE, session_cookie);
    response.headers_mut().append(SET_COOKIE, refresh_cookie);
    Ok(response)
}

pub(crate) async fn login_route(
    State(state): State<ProductionState>,
    request: Request,
) -> Response {
    let result = async {
        let config = state.config()?;
        validate_origin(&config, request.headers())?;
        let (mut parts, body) = request.into_parts();
        let ConnectInfo(peer) = ConnectInfo::<SocketAddr>::from_request_parts(&mut parts, &state)
            .await
            .map_err(|_| ApiError::Unavailable)?;
        let request = Request::from_parts(parts, body);
        let peer_lock = state.peer_login_lock(peer.ip())?;
        let peer_guard = peer_lock.lock().await;
        let result = async {
            let now = state.clock.now();
            state.precheck_login(peer.ip(), now)?;
            let password = read_password_limited(request).await?;
            if let Err(error) = verify_password_bounded(&state, password).await {
                if error == ApiError::Denied
                    && state.record_login_failure(peer.ip(), state.clock.now())?
                {
                    return Err(ApiError::Limited);
                }
                return Err(error);
            }
            let now = state.clock.now();
            state.precheck_login(peer.ip(), now)?;
            let response = issue_session_pair(&state, &config, now, None)?;
            state.clear_login_failures(peer.ip())?;
            Ok::<Response, ApiError>(response)
        }
        .await;
        drop(peer_guard);
        result
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

pub(crate) async fn refresh_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    let config = match state.config() {
        Ok(config) => config,
        Err(error) => return error.into_response(),
    };
    if let Err(error) = validate_origin(&config, &headers) {
        return error.into_response();
    }
    let cookies = cookie_headers(&headers);
    let Ok(Some(refresh_token)) = config.parse_refresh_cookie_headers(&cookies) else {
        return clear_all_cookies_on_denied(&state, &headers, ApiError::Denied);
    };
    let now = state.clock.now();
    let Ok(refresh_claims) = config.refresh_codec().verify(&refresh_token, now) else {
        return clear_all_cookies_on_denied(&state, &headers, ApiError::Denied);
    };

    let matched = {
        let Ok(mut refresh_state) = state.refresh_state.lock() else {
            return ApiError::Unavailable.into_response();
        };
        refresh_state
            .active_refresh
            .remove(&refresh_claims.id())
            .is_some_and(|entry| {
                entry.family_id == refresh_claims.family_id()
                    && entry.expires_at == refresh_claims.expires_at()
            })
    };

    if !matched {
        revoke_family(&state, refresh_claims.family_id());
        return clear_all_cookies_on_denied(&state, &headers, ApiError::Denied);
    }

    match issue_session_pair(&state, &config, now, Some(refresh_claims.family_id())) {
        Ok(response) => response,
        Err(error) => error.into_response(),
    }
}

pub(crate) async fn session_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    match authenticate_production(&state, &headers) {
        Ok(_) => (StatusCode::OK, Json(json!({"authenticated": true}))).into_response(),
        Err(error) => clear_cookie_on_denied(&state, &headers, error),
    }
}

pub(crate) async fn csrf_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    match authenticate_production(&state, &headers) {
        Ok(authenticated) => {
            let Some(config) = state.config.as_ref() else {
                return ApiError::Unavailable.into_response();
            };
            let token: CsrfToken = config.csrf_token(&authenticated.claims);
            (
                StatusCode::OK,
                Json(json!({"csrfToken": token.expose_for_response()})),
            )
                .into_response()
        }
        Err(error) => clear_cookie_on_denied(&state, &headers, error),
    }
}

pub(crate) async fn logout_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    let config = match state.config() {
        Ok(config) => config,
        Err(error) => return error.into_response(),
    };
    let authenticated = match authenticate_production(&state, &headers) {
        Ok(authenticated) => authenticated,
        Err(error) => return clear_cookie_on_denied(&state, &headers, error),
    };
    if let Err(error) = authorize_authenticated_mutation(&config, &authenticated, &headers) {
        return error.into_response();
    }
    let family_id = {
        let active_removed = state
            .active
            .lock()
            .ok()
            .and_then(|mut active| active.remove(&authenticated.claims.id()));
        let _ = active_removed;
        state
            .refresh_state
            .lock()
            .ok()
            .and_then(|mut refresh_state| {
                refresh_state
                    .session_families
                    .remove(&authenticated.claims.id())
            })
    };
    if let Some(family_id) = family_id {
        revoke_family(&state, family_id);
    }
    let mut response = (StatusCode::OK, Json(json!({"authenticated": false}))).into_response();
    clear_both_auth_cookies(&config, response.headers_mut());
    response
}
