//! Typed synthetic API boundary for T3.
//!
//! Dashboard authentication is an explicit synthetic domain distinct from the
//! CLI-token domain. Production wiring has no fixture responder and fails
//! closed. No provider, network, environment, session, or re-auth behavior is
//! implemented or claimed.

use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

use axum::{
    Json, Router,
    body::to_bytes,
    extract::{Path, Request, State},
    http::{HeaderMap, StatusCode, header::CONTENT_TYPE},
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use serde_json::{Map, Value, json};

pub const DASHBOARD_AUTH_HEADER: &str = "x-routrix-dashboard-auth";
const MAX_BODY_BYTES: usize = 64 * 1024;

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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiError {
    Unavailable,
    Denied,
    InvalidInput,
    NotFound,
}

impl ApiError {
    pub fn status(self) -> StatusCode {
        match self {
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::Denied => StatusCode::UNAUTHORIZED,
            Self::InvalidInput => StatusCode::BAD_REQUEST,
            Self::NotFound => StatusCode::NOT_FOUND,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let message = match self {
            Self::Unavailable => "dashboard auth unavailable",
            Self::Denied => "dashboard auth denied",
            Self::InvalidInput => "invalid request",
            Self::NotFound => "alias not found",
        };
        (self.status(), Json(json!({"error": message}))).into_response()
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
struct ApiState {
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
    fn fixture(verifier: DashboardAuthVerifier) -> Self {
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

fn require_json(headers: &HeaderMap) -> Result<(), ApiError> {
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

async fn request_json(request: Request) -> Result<Value, ApiError> {
    require_json(request.headers())?;
    let bytes = to_bytes(request.into_body(), MAX_BODY_BYTES)
        .await
        .map_err(|_| ApiError::InvalidInput)?;
    serde_json::from_slice(&bytes).map_err(|_| ApiError::InvalidInput)
}

async fn chat_route(
    State(state): State<ApiState>,
    headers: HeaderMap,
    request: Request,
) -> Result<(StatusCode, Json<Value>), ApiError> {
    // Authentication intentionally precedes content type, body, and request
    // parsing, so malformed unauthenticated requests remain 401/503.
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

fn strict_alias_object(value: &Value) -> Result<&Map<String, Value>, ApiError> {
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

fn router_with_state(state: ApiState) -> Router {
    Router::new()
        .route("/api/dashboard/chat/completions", post(chat_route))
        .route("/api/models/alias", put(alias_put_route))
        .route("/api/models/alias/{alias}", get(alias_get_route))
        .with_state(state)
}

/// Production wiring cannot enable synthetic chat success. Even valid auth
/// therefore yields an explicit unavailable response for chat.
pub fn router(verifier: DashboardAuthVerifier) -> Router {
    router_with_state(ApiState::production(verifier))
}

/// Compile-time E2E-only fixture router. The fixed credential is synthetic,
/// non-secret test data and is unavailable from default production builds.
#[cfg(feature = "e2e-fixture")]
pub fn e2e_fixture_router() -> Router {
    const E2E_CREDENTIAL: &str = "routrix-e2e-synthetic-dashboard";
    let verifier = DashboardAuthVerifier::configured(E2E_CREDENTIAL)
        .expect("fixed E2E credential is non-empty");
    router_with_state(ApiState::fixture(verifier))
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{
        body::Body,
        http::{HeaderValue, Method},
    };
    use tower::ServiceExt;

    const TOKEN: &str = "dashboard-synthetic-token";

    fn verifier() -> DashboardAuthVerifier {
        DashboardAuthVerifier::configured(TOKEN).unwrap()
    }

    fn fixture_router() -> Router {
        router_with_state(ApiState::fixture(verifier()))
    }

    fn request(method: Method, uri: &str, token: Option<&str>, body: &str) -> Request {
        let mut builder = Request::builder().method(method).uri(uri);
        if let Some(token) = token {
            builder = builder.header(DASHBOARD_AUTH_HEADER, token);
        }
        builder
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(body.to_owned()))
            .unwrap()
    }

    async fn response_json(response: Response) -> Value {
        let bytes = to_bytes(response.into_body(), MAX_BODY_BYTES)
            .await
            .unwrap();
        serde_json::from_slice(&bytes).unwrap()
    }

    #[tokio::test]
    async fn invalid_encoding_and_duplicates_are_denied_through_routes() {
        let invalid = HeaderValue::from_bytes(&[0xff]).unwrap();
        for values in [
            vec![invalid.clone()],
            vec![HeaderValue::from_static(TOKEN), invalid.clone()],
            vec![invalid.clone(), HeaderValue::from_static(TOKEN)],
        ] {
            let mut request = request(
                Method::POST,
                "/api/dashboard/chat/completions",
                None,
                r#"{"requireLogin":true}"#,
            );
            for value in values {
                request.headers_mut().append(DASHBOARD_AUTH_HEADER, value);
            }
            let response = fixture_router().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        }
    }

    #[tokio::test]
    async fn auth_precedes_malformed_or_unsupported_body() {
        for token in [None, Some("forged")] {
            let mut request = request(Method::POST, "/api/dashboard/chat/completions", token, "{");
            request.headers_mut().remove(CONTENT_TYPE);
            let response = fixture_router().oneshot(request).await.unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        }
        let mut request = request(
            Method::POST,
            "/api/dashboard/chat/completions",
            Some(TOKEN),
            "{",
        );
        request.headers_mut().remove(CONTENT_TYPE);
        let response = router(verifier()).oneshot(request).await.unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn fixture_chat_success_and_production_unavailable_are_route_level() {
        let body = r#"{"requireLogin":false,"modelAlias":"fast"}"#;
        let response = fixture_router()
            .oneshot(request(
                Method::POST,
                "/api/dashboard/chat/completions",
                Some(TOKEN),
                body,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let json = response_json(response).await;
        assert_eq!(json["synthetic"], true);
        assert!(json["provider"].is_null());

        let response = router(verifier())
            .oneshot(request(
                Method::POST,
                "/api/dashboard/chat/completions",
                Some(TOKEN),
                body,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[tokio::test]
    async fn missing_invalid_and_duplicate_auth_are_401_routes() {
        for token in [None, Some("forged"), Some("")] {
            let response = fixture_router()
                .oneshot(request(
                    Method::POST,
                    "/api/dashboard/chat/completions",
                    token,
                    r#"{"requireLogin":true}"#,
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        }
        let mut duplicate = request(
            Method::POST,
            "/api/dashboard/chat/completions",
            Some(TOKEN),
            r#"{"requireLogin":true}"#,
        );
        duplicate
            .headers_mut()
            .append(DASHBOARD_AUTH_HEADER, HeaderValue::from_static(TOKEN));
        assert_eq!(
            fixture_router().oneshot(duplicate).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn unconfigured_and_cli_domain_fail_closed() {
        let body = r#"{"requireLogin":true}"#;
        let response = router(DashboardAuthVerifier::unconfigured())
            .oneshot(request(
                Method::POST,
                "/api/dashboard/chat/completions",
                Some("anything"),
                body,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
        let response = fixture_router()
            .oneshot(request(
                Method::POST,
                "/api/dashboard/chat/completions",
                Some("configured-token"),
                body,
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn strict_chat_schema_rejects_invalid_shapes() {
        for body in [
            "null",
            "[]",
            "{}",
            r#"{"requireLogin":null}"#,
            r#"{"requireLogin":"false"}"#,
            r#"{"requireLogin":false,"modelAlias":null}"#,
            r#"{"requireLogin":false,"modelAlias":""}"#,
            r#"{"requireLogin":false,"modelAlias":1}"#,
            r#"{"requireLogin":false,"unknown":true}"#,
        ] {
            let response = fixture_router()
                .oneshot(request(
                    Method::POST,
                    "/api/dashboard/chat/completions",
                    Some(TOKEN),
                    body,
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST, "body={body}");
        }
    }

    #[tokio::test]
    async fn alias_put_get_share_state_and_support_same_and_overwrite() {
        let router = fixture_router();
        for body in [
            r#"{"alias":"fast","model":"model-a"}"#,
            r#"{"alias":"fast","model":"model-a"}"#,
            r#"{"alias":"fast","model":"model-b"}"#,
        ] {
            let response = router
                .clone()
                .oneshot(request(Method::PUT, "/api/models/alias", Some(TOKEN), body))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::OK);
        }
        let response = router
            .oneshot(request(
                Method::GET,
                "/api/models/alias/fast",
                Some(TOKEN),
                "",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response_json(response).await["model"], "model-b");
    }

    #[tokio::test]
    async fn alias_auth_validation_and_unknown_are_route_level() {
        let router = fixture_router();
        for method in [Method::PUT, Method::GET] {
            let uri = if method == Method::PUT {
                "/api/models/alias"
            } else {
                "/api/models/alias/fast"
            };
            let response = router
                .clone()
                .oneshot(request(
                    method,
                    uri,
                    None,
                    r#"{"alias":"fast","model":"m"}"#,
                ))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        }
        for body in [
            "{",
            r#"{"alias":"","model":"m"}"#,
            r#"{"alias":"a","model":""}"#,
            r#"{"alias":"a","model":"m","extra":1}"#,
        ] {
            let response = router
                .clone()
                .oneshot(request(Method::PUT, "/api/models/alias", Some(TOKEN), body))
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        }
        let response = router
            .oneshot(request(
                Method::GET,
                "/api/models/alias/unknown",
                Some(TOKEN),
                "",
            ))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[test]
    fn dashboard_verifier_debug_does_not_echo_token() {
        let output = format!("{:?}", verifier());
        assert!(!output.contains(TOKEN));
        assert!(output.contains("REDACTED"));
    }
}
