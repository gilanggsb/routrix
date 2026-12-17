use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
};
use serde_json::{Map, Value, json};

use crate::routes;

use super::{ApiError, DASHBOARD_AUTH_HEADER, request_json, with_http_observability};

#[derive(Clone)]
pub struct DashboardAuthVerifier {
    configured: Option<String>,
}

impl std::fmt::Debug for DashboardAuthVerifier {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("DashboardAuthVerifier([REDACTED])")
    }
}

impl DashboardAuthVerifier {
    pub fn configured(value: &str) -> Result<Self, ApiError> {
        if value.is_empty() {
            return Err(ApiError::Unavailable);
        }
        Ok(Self {
            configured: Some(value.to_owned()),
        })
    }

    pub fn unconfigured() -> Self {
        Self { configured: None }
    }

    fn verify_headers(&self, headers: &HeaderMap) -> Result<(), ApiError> {
        let configured = self.configured.as_deref().ok_or(ApiError::Unavailable)?;
        let values = headers.get_all(DASHBOARD_AUTH_HEADER);
        let mut iterator = values.iter();
        let value = iterator.next().ok_or(ApiError::Denied)?;
        if iterator.next().is_some() {
            return Err(ApiError::Denied);
        }
        let value = value.to_str().map_err(|_| ApiError::Denied)?;
        if value.is_empty() || value != configured {
            return Err(ApiError::Denied);
        }
        Ok(())
    }
}

#[derive(Clone, Default)]
pub struct AliasService {
    aliases: Arc<Mutex<BTreeMap<String, String>>>,
}

impl AliasService {
    pub fn new() -> Self {
        Self::default()
    }

    /// Argument order is exactly `setModelAlias(alias, model)`.
    pub fn set_model_alias(&self, alias: &str, model: &str) -> Result<(), ApiError> {
        if alias.is_empty() || model.is_empty() {
            return Err(ApiError::InvalidInput);
        }
        self.aliases
            .lock()
            .map_err(|_| ApiError::Unavailable)?
            .insert(alias.to_owned(), model.to_owned());
        Ok(())
    }

    pub fn resolve_alias(&self, alias: &str) -> Result<String, ApiError> {
        if alias.is_empty() {
            return Err(ApiError::InvalidInput);
        }
        self.aliases
            .lock()
            .map_err(|_| ApiError::Unavailable)?
            .get(alias)
            .cloned()
            .ok_or(ApiError::NotFound)
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct ChatCompletionsRequest {
    pub require_login: bool,
    pub model_alias: Option<String>,
}

impl ChatCompletionsRequest {
    pub fn parse(value: &Value) -> Result<Self, ApiError> {
        let object = value.as_object().ok_or(ApiError::InvalidInput)?;
        if object
            .keys()
            .any(|key| key != "requireLogin" && key != "modelAlias")
        {
            return Err(ApiError::InvalidInput);
        }
        let require_login = object
            .get("requireLogin")
            .and_then(Value::as_bool)
            .ok_or(ApiError::InvalidInput)?;
        let model_alias = match object.get("modelAlias") {
            None => None,
            Some(Value::String(alias)) if !alias.is_empty() => Some(alias.clone()),
            Some(_) => return Err(ApiError::InvalidInput),
        };
        Ok(Self {
            require_login,
            model_alias,
        })
    }

    fn response(&self) -> Value {
        json!({
            "synthetic": true,
            "provider": null,
            "model": self.model_alias,
            "choices": []
        })
    }
}

#[derive(Clone)]
pub(crate) struct ApiState {
    verifier: DashboardAuthVerifier,
    aliases: AliasService,
    fixture_enabled: bool,
}

impl ApiState {
    fn production(verifier: DashboardAuthVerifier) -> Self {
        Self {
            verifier,
            aliases: AliasService::new(),
            fixture_enabled: false,
        }
    }

    #[cfg(any(test, feature = "e2e-fixture"))]
    pub(crate) fn fixture(verifier: DashboardAuthVerifier) -> Self {
        Self {
            verifier,
            aliases: AliasService::new(),
            fixture_enabled: true,
        }
    }
}

fn authenticate(state: &ApiState, headers: &HeaderMap) -> Result<(), ApiError> {
    state.verifier.verify_headers(headers)
}

async fn chat_route(
    State(state): State<ApiState>,
    headers: HeaderMap,
    request: Request,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    authenticate(&state, &headers)?;
    if !state.fixture_enabled {
        return Err(ApiError::Unavailable);
    }
    let parsed = ChatCompletionsRequest::parse(&request_json(request).await?)?;
    Ok((StatusCode::OK, Json(parsed.response())))
}

async fn alias_put_route(
    State(state): State<ApiState>,
    headers: HeaderMap,
    request: Request,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    authenticate(&state, &headers)?;
    let value = request_json(request).await?;
    let object = strict_alias_object(&value)?;
    let alias = object
        .get("alias")
        .and_then(Value::as_str)
        .ok_or(ApiError::InvalidInput)?;
    let model = object
        .get("model")
        .and_then(Value::as_str)
        .ok_or(ApiError::InvalidInput)?;
    state.aliases.set_model_alias(alias, model)?;
    Ok((
        StatusCode::OK,
        Json(json!({"alias": alias, "model": model})),
    ))
}

pub(crate) fn strict_alias_object(value: &Value) -> Result<&Map<String, Value>, ApiError> {
    let object = value.as_object().ok_or(ApiError::InvalidInput)?;
    if object.len() != 2 || object.keys().any(|key| key != "alias" && key != "model") {
        return Err(ApiError::InvalidInput);
    }
    Ok(object)
}

async fn alias_get_route(
    State(state): State<ApiState>,
    headers: HeaderMap,
    Path(alias): Path<String>,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    authenticate(&state, &headers)?;
    let model = state.aliases.resolve_alias(&alias)?;
    Ok((
        StatusCode::OK,
        Json(json!({"alias": alias, "model": model})),
    ))
}

pub(crate) fn router_with_state(state: ApiState) -> Router {
    with_http_observability(
        Router::new()
            .route(routes::DASHBOARD_CHAT_COMPLETIONS, post(chat_route))
            .route(routes::MODELS_ALIAS, put(alias_put_route))
            .route(routes::MODELS_ALIAS_BY_NAME, get(alias_get_route))
            .with_state(state),
    )
}

/// Legacy synthetic-auth router retained for isolated compatibility tests.
pub fn router(verifier: DashboardAuthVerifier) -> Router {
    router_with_state(ApiState::production(verifier))
}

/// Compile-time E2E-only fixture router.
#[cfg(feature = "e2e-fixture")]
pub fn e2e_fixture_router() -> Router {
    const E2E_CREDENTIAL: &str = "routrix-e2e-synthetic-dashboard";
    let verifier = DashboardAuthVerifier::configured(E2E_CREDENTIAL)
        .expect("fixed E2E credential is non-empty");
    router_with_state(ApiState::fixture(verifier))
}
