//! Typed synthetic API boundary for T3.
//!
//! Dashboard authentication is an explicit synthetic domain distinct from the
//! CLI-token domain. Production wiring has no fixture responder and fails
//! closed. No provider, network, environment, session, or re-auth behavior is
//! implemented or claimed.

use std::{
    collections::{BTreeMap, HashMap},
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex, Weak},
    time::{SystemTime, UNIX_EPOCH},
};

use axum::{
    Json, Router,
    body::to_bytes,
    extract::{ConnectInfo, FromRequestParts, Path, Request, State},
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{CONTENT_TYPE, COOKIE, ORIGIN, SET_COOKIE},
    },
    response::{IntoResponse, Response},
    routing::{get, patch, post, put},
};
use serde_json::{Map, Value, json};
use tokio::sync::Semaphore;

use crate::{
    auth::{AuthConfig, CsrfToken, MAX_SECRET_BYTES, SessionClaims},
    db::{Database, DbError},
    keys::{ExternalKeyProvider, KeyError},
};

pub const DASHBOARD_AUTH_HEADER: &str = "x-routrix-dashboard-auth";
pub const CLI_TOKEN_HEADER: &str = "x-routrix-cli-token";
pub const REAUTH_PASSWORD_HEADER: &str = "x-routrix-reauth-password";
const MAX_BODY_BYTES: usize = 64 * 1024;
const MAX_DATABASE_IMPORT_BYTES: usize = 2 * 1024 * 1024;
pub const MAX_LOGIN_BODY_BYTES: usize = 8 * 1024;
pub const PBKDF2_MAX_CONCURRENCY: usize = 8;
pub const LOGIN_FAILURE_THRESHOLD: u32 = 5;
pub const LOGIN_FAILURE_WINDOW_SECS: u64 = 60;
pub const LOGIN_LOCKOUT_SECS: u64 = 120;
const CSRF_HEADER: &str = "x-csrf-token";
const SEC_FETCH_SITE: &str = "sec-fetch-site";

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
    TooLarge,
    Limited,
    NotFound,
}

impl ApiError {
    pub fn status(self) -> StatusCode {
        match self {
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::Denied => StatusCode::UNAUTHORIZED,
            Self::InvalidInput => StatusCode::BAD_REQUEST,
            Self::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::Limited => StatusCode::TOO_MANY_REQUESTS,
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
            Self::TooLarge => "request too large",
            Self::Limited => "request limited",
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

async fn request_json_limited(request: Request, max_bytes: usize) -> Result<Value, ApiError> {
    require_json(request.headers())?;
    let bytes = to_bytes(request.into_body(), max_bytes)
        .await
        .map_err(|_| ApiError::InvalidInput)?;
    serde_json::from_slice(&bytes).map_err(|_| ApiError::InvalidInput)
}

async fn request_json(request: Request) -> Result<Value, ApiError> {
    request_json_limited(request, MAX_BODY_BYTES).await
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

/// Legacy synthetic-auth router retained for isolated compatibility tests.
/// Production runtime wiring uses `production_router` instead.
pub fn router(verifier: DashboardAuthVerifier) -> Router {
    router_with_state(ApiState::production(verifier))
}

pub trait Clock: Send + Sync {
    fn now(&self) -> u64;
}

#[derive(Debug, Default)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_secs())
            .unwrap_or(0)
    }
}

#[derive(Debug)]
pub struct ManualClock {
    now: std::sync::atomic::AtomicU64,
}

impl ManualClock {
    pub fn new(now: u64) -> Self {
        Self {
            now: std::sync::atomic::AtomicU64::new(now),
        }
    }

    pub fn set(&self, now: u64) {
        self.now.store(now, std::sync::atomic::Ordering::SeqCst);
    }
}

impl Clock for ManualClock {
    fn now(&self) -> u64 {
        self.now.load(std::sync::atomic::Ordering::SeqCst)
    }
}

#[derive(Clone)]
struct ProductionState {
    config: Option<Arc<AuthConfig>>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    aliases: AliasService,
    clock: Arc<dyn Clock>,
    active: Arc<Mutex<HashMap<[u8; 16], u64>>>,
    limiter: Arc<Mutex<HashMap<IpAddr, LoginBucket>>>,
    peer_login_locks: Arc<Mutex<HashMap<IpAddr, Weak<tokio::sync::Mutex<()>>>>>,
    blocking: Arc<Semaphore>,
}

#[derive(Clone, Copy)]
struct LoginBucket {
    failures: u32,
    window_started: u64,
    locked_until: u64,
}

struct Authenticated {
    claims: SessionClaims,
}

impl ProductionState {
    fn config(&self) -> Result<Arc<AuthConfig>, ApiError> {
        self.config.clone().ok_or(ApiError::Unavailable)
    }

    fn persistence(&self) -> Result<(Arc<Database>, Arc<dyn ExternalKeyProvider>), ApiError> {
        match (self.db.as_ref(), self.keys.as_ref()) {
            (Some(db), Some(keys)) => Ok((db.clone(), keys.clone())),
            _ => Err(ApiError::Unavailable),
        }
    }

    fn precheck_login(&self, peer: IpAddr, now: u64) -> Result<(), ApiError> {
        let mut limiter = self.limiter.lock().map_err(|_| ApiError::Unavailable)?;
        if let Some(bucket) = limiter.get_mut(&peer) {
            if bucket.locked_until > now {
                return Err(ApiError::Limited);
            }
            if now.saturating_sub(bucket.window_started) >= LOGIN_FAILURE_WINDOW_SECS {
                limiter.remove(&peer);
            }
        }
        Ok(())
    }

    fn record_login_failure(&self, peer: IpAddr, now: u64) -> Result<bool, ApiError> {
        let mut limiter = self.limiter.lock().map_err(|_| ApiError::Unavailable)?;
        let bucket = limiter.entry(peer).or_insert(LoginBucket {
            failures: 0,
            window_started: now,
            locked_until: 0,
        });
        if now.saturating_sub(bucket.window_started) >= LOGIN_FAILURE_WINDOW_SECS {
            *bucket = LoginBucket {
                failures: 0,
                window_started: now,
                locked_until: 0,
            };
        }
        bucket.failures = bucket.failures.saturating_add(1);
        if bucket.failures >= LOGIN_FAILURE_THRESHOLD {
            bucket.locked_until = now.saturating_add(LOGIN_LOCKOUT_SECS);
        }
        Ok(bucket.locked_until > now)
    }

    fn clear_login_failures(&self, peer: IpAddr) -> Result<(), ApiError> {
        self.limiter
            .lock()
            .map_err(|_| ApiError::Unavailable)?
            .remove(&peer);
        Ok(())
    }

    fn peer_login_lock(&self, peer: IpAddr) -> Result<Arc<tokio::sync::Mutex<()>>, ApiError> {
        let mut locks = self
            .peer_login_locks
            .lock()
            .map_err(|_| ApiError::Unavailable)?;
        if let Some(existing) = locks.get(&peer).and_then(Weak::upgrade) {
            return Ok(existing);
        }
        let peer_lock = Arc::new(tokio::sync::Mutex::new(()));
        locks.insert(peer, Arc::downgrade(&peer_lock));
        Ok(peer_lock)
    }
}

#[cfg(test)]
fn production_state(config: Option<AuthConfig>, clock: Arc<dyn Clock>) -> ProductionState {
    production_state_with_persistence(config, None, None, clock)
}

fn production_state_with_persistence(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    clock: Arc<dyn Clock>,
) -> ProductionState {
    ProductionState {
        config: config.map(Arc::new),
        db,
        keys,
        aliases: AliasService::new(),
        clock,
        active: Arc::new(Mutex::new(HashMap::new())),
        limiter: Arc::new(Mutex::new(HashMap::new())),
        peer_login_locks: Arc::new(Mutex::new(HashMap::new())),
        blocking: Arc::new(Semaphore::new(PBKDF2_MAX_CONCURRENCY)),
    }
}

fn production_router_from_state(state: ProductionState) -> Router {
    Router::new()
        .route("/api/auth/login", post(login_route))
        .route("/api/auth/session", get(session_route))
        .route("/api/auth/csrf", get(csrf_route))
        .route("/api/auth/logout", post(logout_route))
        .route(
            "/api/dashboard/chat/completions",
            post(production_chat_route),
        )
        .route("/api/models/alias", put(production_alias_put_route))
        .route("/api/models/alias/{alias}", get(production_alias_get_route))
        .route("/api/settings", get(settings_get_route))
        .route("/api/settings", patch(settings_patch_route))
        .route("/api/settings/database", get(database_export_route))
        .route("/api/settings/database", post(database_import_route))
        .with_state(state)
}

pub fn production_router(config: Option<AuthConfig>, clock: Arc<dyn Clock>) -> Router {
    production_router_with_persistence(config, None, None, clock)
}

pub fn production_router_with_persistence(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    clock: Arc<dyn Clock>,
) -> Router {
    production_router_from_state(production_state_with_persistence(config, db, keys, clock))
}

/// Test/embedded use without a real listener supplies a deterministic peer.
pub fn production_router_with_mock_peer(
    config: Option<AuthConfig>,
    clock: Arc<dyn Clock>,
    peer: SocketAddr,
) -> Router {
    production_router(config, clock).layer(axum::extract::connect_info::MockConnectInfo(peer))
}

pub fn production_router_with_persistence_and_mock_peer(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    clock: Arc<dyn Clock>,
    peer: SocketAddr,
) -> Router {
    production_router_with_persistence(config, db, keys, clock)
        .layer(axum::extract::connect_info::MockConnectInfo(peer))
}

fn exact_header<'a>(headers: &'a HeaderMap, name: &str) -> Result<&'a str, ApiError> {
    let mut values = headers.get_all(name).iter();
    let value = values.next().ok_or(ApiError::Denied)?;
    if values.next().is_some() {
        return Err(ApiError::Denied);
    }
    value.to_str().map_err(|_| ApiError::Denied)
}

fn validate_origin(config: &AuthConfig, headers: &HeaderMap) -> Result<(), ApiError> {
    let origin = exact_header(headers, ORIGIN.as_str())?;
    if origin == "null" || origin != config.canonical_origin() {
        return Err(ApiError::Denied);
    }
    if exact_header(headers, SEC_FETCH_SITE)? != "same-origin" {
        return Err(ApiError::Denied);
    }
    Ok(())
}

fn cookie_headers(headers: &HeaderMap) -> Vec<&[u8]> {
    headers
        .get_all(COOKIE)
        .iter()
        .map(HeaderValue::as_bytes)
        .collect()
}

fn authenticate_production(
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

fn clear_cookie_on_denied(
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
        if let Some(config) = state.config.as_ref() {
            if let Ok(value) = HeaderValue::from_str(&config.clear_session_cookie()) {
                response.headers_mut().append(SET_COOKIE, value);
            }
        }
    }
    response
}

async fn read_password_limited(request: Request) -> Result<Vec<u8>, ApiError> {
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
        while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
            cursor += 1;
        }
        if bytes.get(cursor) == Some(&b'}') {
            return Ok(keys);
        }
        if bytes.get(cursor) != Some(&b'"') {
            return Err(ApiError::InvalidInput);
        }
        let key_start = cursor;
        cursor += 1;
        let mut escaped = false;
        while let Some(byte) = bytes.get(cursor) {
            cursor += 1;
            if escaped {
                escaped = false;
            } else if *byte == b'\\' {
                escaped = true;
            } else if *byte == b'"' {
                break;
            }
        }
        let key = serde_json::from_slice::<String>(&bytes[key_start..cursor])
            .map_err(|_| ApiError::InvalidInput)?;
        keys.push(key);
        while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
            cursor += 1;
        }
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
        while bytes.get(cursor).is_some_and(u8::is_ascii_whitespace) {
            cursor += 1;
        }
        match bytes.get(cursor) {
            Some(b',') => cursor += 1,
            Some(b'}') => return Ok(keys),
            _ => return Err(ApiError::InvalidInput),
        }
    }
}

async fn verify_password_bounded(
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

async fn login_route(State(state): State<ProductionState>, request: Request) -> Response {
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
            let token = config
                .session_codec()
                .issue(now)
                .map_err(|_| ApiError::Unavailable)?;
            let claims = config
                .session_codec()
                .verify(&token, now)
                .map_err(|_| ApiError::Unavailable)?;
            state
                .active
                .lock()
                .map_err(|_| ApiError::Unavailable)?
                .insert(claims.id(), claims.expires_at());
            state.clear_login_failures(peer.ip())?;
            let cookie = HeaderValue::from_str(&config.session_cookie(&token))
                .map_err(|_| ApiError::Unavailable)?;
            let mut response =
                (StatusCode::OK, Json(json!({"authenticated": true}))).into_response();
            response.headers_mut().append(SET_COOKIE, cookie);
            Ok::<Response, ApiError>(response)
        }
        .await;
        drop(peer_guard);
        result
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn session_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
    match authenticate_production(&state, &headers) {
        Ok(_) => (StatusCode::OK, Json(json!({"authenticated": true}))).into_response(),
        Err(error) => clear_cookie_on_denied(&state, &headers, error),
    }
}

async fn csrf_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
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

fn authorize_authenticated_mutation(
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

fn authorize_mutation(
    state: &ProductionState,
    headers: &HeaderMap,
) -> Result<Authenticated, ApiError> {
    let config = state.config()?;
    let authenticated = authenticate_production(state, headers)?;
    authorize_authenticated_mutation(&config, &authenticated, headers)?;
    Ok(authenticated)
}

async fn logout_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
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
    if let Ok(mut active) = state.active.lock() {
        active.remove(&authenticated.claims.id());
    }
    let mut response = (StatusCode::OK, Json(json!({"authenticated": false}))).into_response();
    if let Ok(value) = HeaderValue::from_str(&config.clear_session_cookie()) {
        response.headers_mut().append(SET_COOKIE, value);
    }
    response
}

async fn production_alias_get_route(
    State(state): State<ProductionState>,
    request: Request,
) -> Response {
    if let Err(error) = authenticate_production(&state, request.headers()) {
        return clear_cookie_on_denied(&state, request.headers(), error);
    }
    let (mut parts, _) = request.into_parts();
    let alias = match Path::<String>::from_request_parts(&mut parts, &()).await {
        Ok(Path(alias)) => alias,
        Err(_) => return ApiError::InvalidInput.into_response(),
    };
    if let Some(db) = state.db.as_ref() {
        return match db.get_alias(&alias).await {
            Ok(Some(model)) => (
                StatusCode::OK,
                Json(json!({"alias": alias, "model": model})),
            )
                .into_response(),
            Ok(None) => ApiError::NotFound.into_response(),
            Err(error) => map_db_error(error).into_response(),
        };
    }
    match state.aliases.resolve_alias(&alias) {
        Ok(model) => (
            StatusCode::OK,
            Json(json!({"alias": alias, "model": model})),
        )
            .into_response(),
        Err(error) => error.into_response(),
    }
}

async fn production_alias_put_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let result = async {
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
        if let Some(db) = state.db.as_ref() {
            db.set_alias(alias, model).await.map_err(map_db_error)?;
        } else {
            state.aliases.set_model_alias(alias, model)?;
        }
        Ok::<Response, ApiError>(
            (
                StatusCode::OK,
                Json(json!({"alias": alias, "model": model})),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn production_chat_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    _request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    ApiError::Unavailable.into_response()
}

fn map_db_error(error: DbError) -> ApiError {
    match error {
        DbError::InvalidInput | DbError::UnsupportedVersion => ApiError::InvalidInput,
        DbError::Key(KeyError::MissingKey) => ApiError::Unavailable,
        DbError::Key(_) => ApiError::InvalidInput,
        DbError::Storage(storage_error) => match storage_error {
            crate::storage::StorageError::InvalidInput
            | crate::storage::StorageError::UnsupportedFormat
            | crate::storage::StorageError::AuthenticationFailed => ApiError::InvalidInput,
            crate::storage::StorageError::MissingKey
            | crate::storage::StorageError::Io
            | crate::storage::StorageError::DurabilityUncertain => ApiError::Unavailable,
        },
        DbError::Permission | DbError::Sqlx | DbError::Io => ApiError::Unavailable,
    }
}

async fn reauth_header_gate(
    state: &ProductionState,
    authenticated: &Authenticated,
    headers: &HeaderMap,
) -> Result<(), ApiError> {
    let password_values: Vec<&[u8]> = headers
        .get_all(REAUTH_PASSWORD_HEADER)
        .iter()
        .map(HeaderValue::as_bytes)
        .collect();
    let cli_values: Vec<&[u8]> = headers
        .get_all(CLI_TOKEN_HEADER)
        .iter()
        .map(HeaderValue::as_bytes)
        .collect();
    let credential = strict_reauth_credential(&password_values, &cli_values)?;
    verify_sensitive_reauth(state, authenticated, credential).await
}

async fn settings_get_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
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

async fn settings_patch_route(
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
        let projected = db.patch_settings(object).await.map_err(map_db_error)?;
        Ok::<Response, ApiError>((StatusCode::OK, Json(projected)).into_response())
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn database_export_route(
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
    match db.export_database(keys.as_ref()).await {
        Ok(exported) => (StatusCode::OK, Json(exported)).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn database_import_route(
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
        let payload = request_json_limited(request, MAX_DATABASE_IMPORT_BYTES).await?;
        db.import_database(keys.as_ref(), &payload)
            .await
            .map_err(map_db_error)?;
        Ok::<Response, ApiError>((StatusCode::OK, Json(json!({"imported": true}))).into_response())
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

/// Sensitive-operation re-authentication contract. Real database export/import
/// routes authenticate an active session (plus CSRF on mutations), then call
/// this verifier before parsing the action body or touching durable state.
pub enum ReauthCredential {
    Password(Vec<u8>),
    CliToken(Vec<u8>),
}

pub fn strict_reauth_credential(
    password_values: &[&[u8]],
    cli_values: &[&[u8]],
) -> Result<ReauthCredential, ApiError> {
    match (password_values, cli_values) {
        ([password], []) if !password.is_empty() && password.len() <= MAX_SECRET_BYTES => {
            Ok(ReauthCredential::Password(password.to_vec()))
        }
        ([], [cli]) if !cli.is_empty() && cli.len() <= MAX_SECRET_BYTES => {
            Ok(ReauthCredential::CliToken(cli.to_vec()))
        }
        _ => Err(ApiError::Denied),
    }
}

async fn verify_sensitive_reauth(
    state: &ProductionState,
    _active_session: &Authenticated,
    credential: ReauthCredential,
) -> Result<(), ApiError> {
    verify_reauth_credential(state.config()?, state.blocking.clone(), credential).await
}

async fn verify_reauth_credential(
    config: Arc<AuthConfig>,
    semaphore: Arc<Semaphore>,
    credential: ReauthCredential,
) -> Result<(), ApiError> {
    let bytes = match &credential {
        ReauthCredential::Password(bytes) | ReauthCredential::CliToken(bytes) => bytes,
    };
    if bytes.is_empty() || bytes.len() > MAX_SECRET_BYTES {
        return Err(ApiError::Denied);
    }
    let permit = semaphore
        .try_acquire_owned()
        .map_err(|_| ApiError::Limited)?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        match credential {
            ReauthCredential::Password(value) => config.verify_password(&value),
            ReauthCredential::CliToken(value) => config.verify_cli_token(&value),
        }
    })
    .await
    .map_err(|_| ApiError::Unavailable)?
    .map_err(|_| ApiError::Denied)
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
    use crate::auth::{CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS};
    use axum::{
        body::Body,
        http::{HeaderValue, Method},
    };
    use ring::rand::SystemRandom;
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
    };
    use tower::ServiceExt;

    const TOKEN: &str = "dashboard-synthetic-token";
    const ORIGIN_VALUE: &str = "http://localhost:20127";
    const PASSWORD: &str = "synthetic-password";
    const CLI_TOKEN: &str = "synthetic-cli-token";

    fn auth_config(mode: CookieTransport) -> AuthConfig {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!(
                "routrix-api-auth-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        let origin = match mode {
            CookieTransport::LoopbackHttp => ORIGIN_VALUE,
            CookieTransport::Https => "https://localhost:20127",
        };
        AuthConfig::provision(
            &path,
            PASSWORD.as_bytes(),
            CLI_TOKEN.as_bytes(),
            mode,
            origin,
            MIN_PBKDF2_ITERATIONS,
            MIN_SESSION_LIFETIME_SECS,
            &SystemRandom::new(),
        )
        .unwrap();
        let config = AuthConfig::load(&path).unwrap();
        fs::remove_file(path).unwrap();
        config
    }

    fn production_test_router(config: AuthConfig, clock: Arc<ManualClock>, peer: &str) -> Router {
        production_router_with_mock_peer(Some(config), clock, peer.parse().unwrap())
    }

    fn production_request(method: Method, uri: &str, body: &str) -> Request {
        Request::builder()
            .method(method)
            .uri(uri)
            .header(CONTENT_TYPE, "application/json")
            .header(ORIGIN, ORIGIN_VALUE)
            .header(SEC_FETCH_SITE, "same-origin")
            .body(Body::from(body.to_owned()))
            .unwrap()
    }

    async fn login(router: &Router, password: &str) -> Response {
        router
            .clone()
            .oneshot(production_request(
                Method::POST,
                "/api/auth/login",
                &format!(r#"{{"password":"{password}"}}"#),
            ))
            .await
            .unwrap()
    }

    fn cookie_from(response: &Response) -> String {
        response
            .headers()
            .get(SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned()
    }

    async fn csrf_for(router: &Router, cookie: &str) -> String {
        let request = Request::builder()
            .uri("/api/auth/csrf")
            .header(COOKIE, cookie)
            .body(Body::empty())
            .unwrap();
        let response = router.clone().oneshot(request).await.unwrap();
        response_json(response).await["csrfToken"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    async fn wait_for_peer_lock_references(state: &ProductionState, peer: IpAddr, minimum: usize) {
        for _ in 0..10_000 {
            let references = state
                .peer_login_locks
                .lock()
                .unwrap()
                .get(&peer)
                .and_then(Weak::upgrade)
                .map(|lock| Arc::strong_count(&lock))
                .unwrap_or(0);
            if references >= minimum {
                return;
            }
            tokio::task::yield_now().await;
        }
        panic!("login attempt did not reach peer admission queue");
    }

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

    #[tokio::test]
    async fn production_unavailable_precedes_malformed_login_body() {
        let request = Request::builder()
            .method(Method::POST)
            .uri("/api/auth/login")
            .body(Body::from("{"))
            .unwrap();
        let response = production_router_with_mock_peer(
            None,
            Arc::new(ManualClock::new(1_000)),
            "127.0.0.1:3000".parse().unwrap(),
        )
        .oneshot(request)
        .await
        .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
    }

    #[test]
    fn production_limits_are_explicit() {
        assert!(MAX_LOGIN_BODY_BYTES <= 8 * 1024);
        assert!(LOGIN_FAILURE_THRESHOLD > 1);
        assert!(PBKDF2_MAX_CONCURRENCY > 0);
    }

    #[tokio::test]
    async fn production_login_rejects_origin_fetch_site_body_and_accepts_valid() {
        let clock = Arc::new(ManualClock::new(1_000));
        let router = production_test_router(
            auth_config(CookieTransport::LoopbackHttp),
            clock,
            "127.0.0.1:3001",
        );
        for origin in [None, Some("null"), Some("https://evil.test")] {
            let mut request = Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(CONTENT_TYPE, "application/json")
                .body(Body::from(format!(r#"{{"password":"{PASSWORD}"}}"#)))
                .unwrap();
            if let Some(origin) = origin {
                request
                    .headers_mut()
                    .insert(ORIGIN, origin.parse().unwrap());
            }
            assert_eq!(
                router.clone().oneshot(request).await.unwrap().status(),
                StatusCode::UNAUTHORIZED
            );
        }
        let mut duplicate = production_request(
            Method::POST,
            "/api/auth/login",
            &format!(r#"{{"password":"{PASSWORD}"}}"#),
        );
        duplicate
            .headers_mut()
            .append(ORIGIN, ORIGIN_VALUE.parse().unwrap());
        assert_eq!(
            router.clone().oneshot(duplicate).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
        let mut missing_fetch = production_request(
            Method::POST,
            "/api/auth/login",
            &format!(r#"{{"password":"{PASSWORD}"}}"#),
        );
        missing_fetch.headers_mut().remove(SEC_FETCH_SITE);
        assert_eq!(
            router
                .clone()
                .oneshot(missing_fetch)
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        let mut duplicate_fetch = production_request(
            Method::POST,
            "/api/auth/login",
            &format!(r#"{{"password":"{PASSWORD}"}}"#),
        );
        duplicate_fetch
            .headers_mut()
            .append(SEC_FETCH_SITE, "same-origin".parse().unwrap());
        assert_eq!(
            router
                .clone()
                .oneshot(duplicate_fetch)
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        for fetch in ["cross-site", "same-site", "none", "invalid"] {
            let mut request = production_request(
                Method::POST,
                "/api/auth/login",
                &format!(r#"{{"password":"{PASSWORD}"}}"#),
            );
            request
                .headers_mut()
                .insert(SEC_FETCH_SITE, fetch.parse().unwrap());
            assert_eq!(
                router.clone().oneshot(request).await.unwrap().status(),
                StatusCode::UNAUTHORIZED
            );
        }
        for (case, body) in [
            "{",
            "{}",
            r#"{"password":1}"#,
            r#"{"password":"x","extra":1}"#,
            r#"{"password":"synthetic-password","password":"invalid"}"#,
            r#"{"password":"invalid","password":"synthetic-password"}"#,
        ]
        .into_iter()
        .enumerate()
        {
            assert_eq!(
                router
                    .clone()
                    .oneshot(production_request(Method::POST, "/api/auth/login", body))
                    .await
                    .unwrap()
                    .status(),
                StatusCode::BAD_REQUEST,
                "invalid login body case {case}"
            );
        }
        assert!(
            router
                .clone()
                .oneshot(production_request(
                    Method::POST,
                    "/api/auth/login",
                    r#"{"password":"invalid"}"#,
                ))
                .await
                .unwrap()
                .status()
                == StatusCode::UNAUTHORIZED
        );
        let oversized = "x".repeat(MAX_LOGIN_BODY_BYTES + 1);
        assert_eq!(
            router
                .clone()
                .oneshot(production_request(
                    Method::POST,
                    "/api/auth/login",
                    &oversized
                ))
                .await
                .unwrap()
                .status(),
            StatusCode::PAYLOAD_TOO_LARGE
        );
        assert_eq!(
            login(&router, "invalid").await.status(),
            StatusCode::UNAUTHORIZED
        );
        let response = login(&router, PASSWORD).await;
        assert_eq!(response.status(), StatusCode::OK);
        let cookie = response
            .headers()
            .get(SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(cookie.contains("routrix_session="));
        assert!(cookie.contains("HttpOnly; SameSite=Lax"));
        assert!(!cookie.contains("Secure"));
    }

    #[tokio::test]
    async fn malformed_alias_path_is_rejected_only_after_config_and_auth() {
        let malformed_uri = "/api/models/alias/%FF";
        let unavailable = production_router_with_mock_peer(
            None,
            Arc::new(ManualClock::new(1_500)),
            "127.0.0.1:3002".parse().unwrap(),
        );
        let response = unavailable
            .oneshot(
                Request::builder()
                    .uri(malformed_uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);

        let configured = production_test_router(
            auth_config(CookieTransport::LoopbackHttp),
            Arc::new(ManualClock::new(1_500)),
            "127.0.0.1:3002",
        );
        let response = configured
            .oneshot(
                Request::builder()
                    .uri(malformed_uri)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }

    #[tokio::test]
    async fn production_session_csrf_mutation_logout_and_runtime_isolation() {
        let clock = Arc::new(ManualClock::new(2_000));
        let router = production_test_router(
            auth_config(CookieTransport::LoopbackHttp),
            clock.clone(),
            "127.0.0.1:3002",
        );
        assert_eq!(
            router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/auth/session")
                        .body(Body::empty())
                        .unwrap()
                )
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        let login_response = login(&router, PASSWORD).await;
        let cookie = cookie_from(&login_response);
        let csrf = csrf_for(&router, &cookie).await;

        let mut malformed = production_request(Method::PUT, "/api/models/alias", "{");
        malformed
            .headers_mut()
            .insert(COOKIE, cookie.parse().unwrap());
        assert_eq!(
            router.clone().oneshot(malformed).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );

        let mut valid = production_request(
            Method::PUT,
            "/api/models/alias",
            r#"{"alias":"fast","model":"m"}"#,
        );
        valid.headers_mut().insert(COOKIE, cookie.parse().unwrap());
        valid
            .headers_mut()
            .insert(CSRF_HEADER, csrf.parse().unwrap());
        assert_eq!(
            router.clone().oneshot(valid).await.unwrap().status(),
            StatusCode::OK
        );

        let mut get_alias = Request::builder()
            .uri("/api/models/alias/fast")
            .body(Body::empty())
            .unwrap();
        get_alias
            .headers_mut()
            .insert(COOKIE, cookie.parse().unwrap());
        assert_eq!(
            router.clone().oneshot(get_alias).await.unwrap().status(),
            StatusCode::OK
        );

        let mut rejected_logout = production_request(Method::POST, "/api/auth/logout", "");
        rejected_logout
            .headers_mut()
            .insert(COOKIE, cookie.parse().unwrap());
        rejected_logout
            .headers_mut()
            .insert(CSRF_HEADER, "wrong".parse().unwrap());
        rejected_logout
            .headers_mut()
            .insert(ORIGIN, "https://evil.test".parse().unwrap());
        let response = router.clone().oneshot(rejected_logout).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(response.headers().get(SET_COOKIE).is_none());
        let still_authenticated = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/auth/session")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(still_authenticated.status(), StatusCode::OK);

        let mut logout = production_request(Method::POST, "/api/auth/logout", "");
        logout.headers_mut().insert(COOKIE, cookie.parse().unwrap());
        logout
            .headers_mut()
            .insert(CSRF_HEADER, csrf.parse().unwrap());
        let response = router.clone().oneshot(logout).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            response
                .headers()
                .get(SET_COOKIE)
                .unwrap()
                .to_str()
                .unwrap()
                .contains("Max-Age=0")
        );

        let replay = Request::builder()
            .uri("/api/auth/session")
            .header(COOKIE, &cookie)
            .body(Body::empty())
            .unwrap();
        let response = router.clone().oneshot(replay).await.unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(response.headers().get(SET_COOKIE).is_some());

        let other = production_test_router(
            auth_config(CookieTransport::LoopbackHttp),
            clock,
            "127.0.0.1:3002",
        );
        let old = Request::builder()
            .uri("/api/auth/session")
            .header(COOKIE, cookie)
            .body(Body::empty())
            .unwrap();
        assert_eq!(
            other.oneshot(old).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn production_https_cookie_and_expiry_clear_are_exact_mode() {
        let clock = Arc::new(ManualClock::new(3_000));
        let router = production_test_router(
            auth_config(CookieTransport::Https),
            clock.clone(),
            "127.0.0.1:3003",
        );
        let mut request = Request::builder()
            .method(Method::POST)
            .uri("/api/auth/login")
            .header(CONTENT_TYPE, "application/json")
            .header(ORIGIN, "https://localhost:20127")
            .body(Body::from(format!(r#"{{"password":"{PASSWORD}"}}"#)))
            .unwrap();
        request
            .headers_mut()
            .insert(SEC_FETCH_SITE, "same-origin".parse().unwrap());
        let response = router.clone().oneshot(request).await.unwrap();
        let set_cookie = response
            .headers()
            .get(SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap();
        assert!(set_cookie.starts_with("__Host-routrix_session="));
        assert!(set_cookie.ends_with("; Secure"));
        let cookie = set_cookie.split(';').next().unwrap().to_owned();
        clock.set(3_000 + MIN_SESSION_LIFETIME_SECS);
        let response = router
            .oneshot(
                Request::builder()
                    .uri("/api/auth/session")
                    .header(COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        let clear = response
            .headers()
            .get(SET_COOKIE)
            .unwrap()
            .to_str()
            .unwrap();
        assert_eq!(
            clear,
            "__Host-routrix_session=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0; Secure"
        );
    }

    #[tokio::test]
    async fn limiter_uses_peer_only_has_boundary_reset_and_isolation() {
        let clock = Arc::new(ManualClock::new(4_000));
        let state = production_state(
            Some(auth_config(CookieTransport::LoopbackHttp)),
            clock.clone(),
        );
        let first = production_router_from_state(state.clone()).layer(
            axum::extract::connect_info::MockConnectInfo(
                "127.0.0.1:4000".parse::<SocketAddr>().unwrap(),
            ),
        );
        for attempt in 1..=LOGIN_FAILURE_THRESHOLD {
            let mut request =
                production_request(Method::POST, "/api/auth/login", r#"{"password":"invalid"}"#);
            request
                .headers_mut()
                .insert("x-forwarded-for", "203.0.113.9".parse().unwrap());
            request
                .headers_mut()
                .insert("x-real-ip", "203.0.113.8".parse().unwrap());
            let status = first.clone().oneshot(request).await.unwrap().status();
            assert_eq!(
                status,
                if attempt == LOGIN_FAILURE_THRESHOLD {
                    StatusCode::TOO_MANY_REQUESTS
                } else {
                    StatusCode::UNAUTHORIZED
                }
            );
        }
        assert_eq!(
            login(&first, PASSWORD).await.status(),
            StatusCode::TOO_MANY_REQUESTS
        );
        let isolated = production_router_from_state(state.clone()).layer(
            axum::extract::connect_info::MockConnectInfo(
                "127.0.0.2:4000".parse::<SocketAddr>().unwrap(),
            ),
        );
        assert_eq!(login(&isolated, PASSWORD).await.status(), StatusCode::OK);
        clock.set(4_000 + LOGIN_LOCKOUT_SECS);
        assert_eq!(login(&first, PASSWORD).await.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn tampered_duplicate_and_wrong_key_sessions_are_denied_and_cleared() {
        let clock = Arc::new(ManualClock::new(5_000));
        let config = auth_config(CookieTransport::LoopbackHttp);
        let router = production_test_router(config.clone(), clock.clone(), "127.0.0.1:5000");
        let cookie = cookie_from(&login(&router, PASSWORD).await);
        let mut tampered = cookie.clone().into_bytes();
        let last = tampered.len() - 1;
        tampered[last] = if tampered[last] == b'a' { b'b' } else { b'a' };
        let tampered = String::from_utf8(tampered).unwrap();
        for supplied in [tampered, format!("{cookie}; {cookie}")] {
            let response = router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/auth/session")
                        .header(COOKIE, supplied)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
            assert!(response.headers().get(SET_COOKIE).is_some());
        }
        let restarted = production_test_router(config.clone(), clock.clone(), "127.0.0.1:5000");
        let response = restarted
            .oneshot(
                Request::builder()
                    .uri("/api/auth/session")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(response.headers().get(SET_COOKIE).is_some());

        let wrong_key = production_test_router(
            auth_config(CookieTransport::LoopbackHttp),
            clock,
            "127.0.0.1:5000",
        );
        let response = wrong_key
            .oneshot(
                Request::builder()
                    .uri("/api/auth/session")
                    .header(COOKIE, cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
        assert!(response.headers().get(SET_COOKIE).is_some());
    }

    #[tokio::test]
    async fn csrf_rejects_wrong_duplicate_and_cross_origin_before_body() {
        let clock = Arc::new(ManualClock::new(6_000));
        let router = production_test_router(
            auth_config(CookieTransport::LoopbackHttp),
            clock,
            "127.0.0.1:6000",
        );
        let cookie = cookie_from(&login(&router, PASSWORD).await);
        let csrf = csrf_for(&router, &cookie).await;

        let mut missing = production_request(Method::PUT, "/api/models/alias", "{");
        missing
            .headers_mut()
            .insert(COOKIE, cookie.parse().unwrap());
        assert_eq!(
            router.clone().oneshot(missing).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );

        let mut wrong = production_request(Method::PUT, "/api/models/alias", "{");
        wrong.headers_mut().insert(COOKIE, cookie.parse().unwrap());
        wrong
            .headers_mut()
            .insert(CSRF_HEADER, "wrong".parse().unwrap());
        assert_eq!(
            router.clone().oneshot(wrong).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );

        let mut duplicate = production_request(Method::PUT, "/api/models/alias", "{");
        duplicate
            .headers_mut()
            .insert(COOKIE, cookie.parse().unwrap());
        duplicate
            .headers_mut()
            .append(CSRF_HEADER, csrf.parse().unwrap());
        duplicate
            .headers_mut()
            .append(CSRF_HEADER, csrf.parse().unwrap());
        assert_eq!(
            router.clone().oneshot(duplicate).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );

        let mut cross = production_request(Method::PUT, "/api/models/alias", "{");
        cross.headers_mut().insert(COOKIE, cookie.parse().unwrap());
        cross
            .headers_mut()
            .insert(CSRF_HEADER, csrf.parse().unwrap());
        cross
            .headers_mut()
            .insert(ORIGIN, "https://evil.test".parse().unwrap());
        assert_eq!(
            router.oneshot(cross).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn concurrent_failures_cannot_bypass_threshold() {
        let clock = Arc::new(ManualClock::new(7_000));
        let router = production_test_router(
            auth_config(CookieTransport::LoopbackHttp),
            clock,
            "127.0.0.1:7000",
        );
        let mut tasks = Vec::new();
        for _ in 0..LOGIN_FAILURE_THRESHOLD {
            let router = router.clone();
            tasks.push(tokio::spawn(async move {
                login(&router, "invalid").await.status()
            }));
        }
        let mut limited = 0;
        for task in tasks {
            if task.await.unwrap() == StatusCode::TOO_MANY_REQUESTS {
                limited += 1;
            }
        }
        assert!(limited >= 1);
        assert_eq!(
            login(&router, PASSWORD).await.status(),
            StatusCode::TOO_MANY_REQUESTS
        );
    }

    #[tokio::test]
    async fn delayed_valid_attempt_after_threshold_is_denied_without_hashing() {
        let clock = Arc::new(ManualClock::new(7_500));
        let state = production_state(
            Some(auth_config(CookieTransport::LoopbackHttp)),
            clock.clone(),
        );
        let peer = "127.0.0.1:7500".parse::<SocketAddr>().unwrap();
        let router = production_router_from_state(state.clone())
            .layer(axum::extract::connect_info::MockConnectInfo(peer));
        let lock = state.peer_login_lock(peer.ip()).unwrap();
        let held = lock.clone().lock_owned().await;
        let mut failures = Vec::new();
        for _ in 0..LOGIN_FAILURE_THRESHOLD {
            let router = router.clone();
            failures.push(tokio::spawn(async move {
                login(&router, "invalid").await.status()
            }));
            wait_for_peer_lock_references(&state, peer.ip(), failures.len() + 2).await;
        }
        let valid = {
            let router = router.clone();
            tokio::spawn(async move { login(&router, PASSWORD).await.status() })
        };
        wait_for_peer_lock_references(&state, peer.ip(), LOGIN_FAILURE_THRESHOLD as usize + 3)
            .await;
        drop(held);

        let mut limited_failures = 0;
        for failure in failures {
            if failure.await.unwrap() == StatusCode::TOO_MANY_REQUESTS {
                limited_failures += 1;
            }
        }
        assert_eq!(limited_failures, 1);
        assert_eq!(valid.await.unwrap(), StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(state.blocking.available_permits(), PBKDF2_MAX_CONCURRENCY);
        clock.set(7_500 + LOGIN_LOCKOUT_SECS);
        assert_eq!(login(&router, PASSWORD).await.status(), StatusCode::OK);
        drop(lock);
        assert!(
            state
                .peer_login_locks
                .lock()
                .unwrap()
                .get(&peer.ip())
                .is_some_and(|lock| lock.upgrade().is_none())
        );
    }

    #[tokio::test]
    async fn forwarded_and_host_headers_do_not_change_origin_or_peer_policy() {
        let clock = Arc::new(ManualClock::new(8_000));
        let router = production_test_router(
            auth_config(CookieTransport::LoopbackHttp),
            clock,
            "127.0.0.1:8000",
        );
        let mut valid = production_request(
            Method::POST,
            "/api/auth/login",
            &format!(r#"{{"password":"{PASSWORD}"}}"#),
        );
        valid
            .headers_mut()
            .insert("host", "evil.test".parse().unwrap());
        valid
            .headers_mut()
            .insert("forwarded", "for=203.0.113.1;proto=https".parse().unwrap());
        valid
            .headers_mut()
            .insert("x-forwarded-host", "evil.test".parse().unwrap());
        valid
            .headers_mut()
            .insert("x-forwarded-proto", "https".parse().unwrap());
        valid
            .headers_mut()
            .insert("x-forwarded-for", "203.0.113.2".parse().unwrap());
        valid
            .headers_mut()
            .insert("x-real-ip", "203.0.113.3".parse().unwrap());
        let response = router.clone().oneshot(valid).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert!(
            !response
                .headers()
                .get(SET_COOKIE)
                .unwrap()
                .to_str()
                .unwrap()
                .contains("Secure")
        );

        let mut forged_origin = production_request(
            Method::POST,
            "/api/auth/login",
            &format!(r#"{{"password":"{PASSWORD}"}}"#),
        );
        forged_origin
            .headers_mut()
            .insert(ORIGIN, "https://evil.test".parse().unwrap());
        forged_origin
            .headers_mut()
            .insert("host", "localhost:20127".parse().unwrap());
        forged_origin
            .headers_mut()
            .insert("x-forwarded-proto", "http".parse().unwrap());
        assert_eq!(
            router.oneshot(forged_origin).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }

    #[tokio::test]
    async fn production_login_rejects_at_global_pbkdf2_capacity_and_recovers() {
        let state = production_state(
            Some(auth_config(CookieTransport::LoopbackHttp)),
            Arc::new(ManualClock::new(8_500)),
        );
        let mut held = Vec::new();
        for _ in 0..PBKDF2_MAX_CONCURRENCY {
            held.push(state.blocking.clone().try_acquire_owned().unwrap());
        }
        assert_eq!(state.blocking.available_permits(), 0);

        let first_peer = production_router_from_state(state.clone()).layer(
            axum::extract::connect_info::MockConnectInfo(
                "127.0.0.1:8500".parse::<SocketAddr>().unwrap(),
            ),
        );
        let second_peer = production_router_from_state(state.clone()).layer(
            axum::extract::connect_info::MockConnectInfo(
                "127.0.0.2:8500".parse::<SocketAddr>().unwrap(),
            ),
        );
        for router in [&first_peer, &second_peer] {
            assert_eq!(
                login(router, PASSWORD).await.status(),
                StatusCode::TOO_MANY_REQUESTS
            );
        }

        drop(held);
        assert_eq!(state.blocking.available_permits(), PBKDF2_MAX_CONCURRENCY);
        assert_eq!(login(&first_peer, PASSWORD).await.status(), StatusCode::OK);
        assert_eq!(login(&second_peer, PASSWORD).await.status(), StatusCode::OK);
    }

    #[tokio::test]
    async fn bounded_blocking_and_reauth_contracts() {
        let raw_config = auth_config(CookieTransport::LoopbackHttp);
        let config = Arc::new(raw_config.clone());
        let semaphore = Arc::new(Semaphore::new(1));
        let held = semaphore.clone().try_acquire_owned().unwrap();
        assert_eq!(
            verify_reauth_credential(
                config.clone(),
                semaphore.clone(),
                ReauthCredential::Password(PASSWORD.as_bytes().to_vec())
            )
            .await,
            Err(ApiError::Limited)
        );
        drop(held);
        assert!(
            verify_reauth_credential(
                config.clone(),
                semaphore.clone(),
                ReauthCredential::Password(PASSWORD.as_bytes().to_vec())
            )
            .await
            .is_ok()
        );
        assert!(
            verify_reauth_credential(
                config.clone(),
                semaphore.clone(),
                ReauthCredential::CliToken(CLI_TOKEN.as_bytes().to_vec())
            )
            .await
            .is_ok()
        );
        for credential in [
            ReauthCredential::Password(Vec::new()),
            ReauthCredential::Password(b"invalid".to_vec()),
            ReauthCredential::CliToken(b"invalid".to_vec()),
            ReauthCredential::CliToken(vec![b'x'; MAX_SECRET_BYTES + 1]),
        ] {
            assert!(
                verify_reauth_credential(config.clone(), semaphore.clone(), credential)
                    .await
                    .is_err()
            );
        }
        assert!(strict_reauth_credential(&[], &[]).is_err());
        assert!(strict_reauth_credential(&[PASSWORD.as_bytes()], &[CLI_TOKEN.as_bytes()]).is_err());
        assert!(
            strict_reauth_credential(&[PASSWORD.as_bytes(), PASSWORD.as_bytes()], &[]).is_err()
        );
        assert!(
            strict_reauth_credential(&[], &[CLI_TOKEN.as_bytes(), CLI_TOKEN.as_bytes()]).is_err()
        );
        let oversized = vec![b'x'; MAX_SECRET_BYTES + 1];
        assert!(strict_reauth_credential(&[&oversized], &[]).is_err());

        let clock = Arc::new(ManualClock::new(9_000));
        let state = production_state(Some(raw_config), clock);
        let token = state
            .config()
            .unwrap()
            .session_codec()
            .issue(9_000)
            .unwrap();
        let claims = state
            .config()
            .unwrap()
            .session_codec()
            .verify(&token, 9_000)
            .unwrap();
        state
            .active
            .lock()
            .unwrap()
            .insert(claims.id(), claims.expires_at());
        let active = Authenticated { claims };
        assert!(
            verify_sensitive_reauth(
                &state,
                &active,
                ReauthCredential::Password(PASSWORD.as_bytes().to_vec())
            )
            .await
            .is_ok()
        );
    }

    #[tokio::test]
    async fn database_routes_enforce_reauth_csrf_redaction_and_atomic_import() {
        use crate::keys::InMemoryKeyProvider;
        use std::sync::atomic::{AtomicU64, Ordering};

        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!(
                "routrix-api-db-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        let _ = std::fs::remove_dir_all(&root);

        let db = Arc::new(Database::open(&root).await.unwrap());
        db.migrate().await.unwrap();
        db.set_mitm_sudo_encrypted_for_test("iv:tag:secret")
            .await
            .unwrap();
        let keys = Arc::new(InMemoryKeyProvider::single(1, [42u8; 32]).unwrap());
        db.insert_api_key(
            keys.as_ref(),
            "k1",
            "issued-secret-api-key",
            "primary",
            "2026-12-09T00:00:00Z",
        )
        .await
        .unwrap();

        let clock = Arc::new(ManualClock::new(10_000));
        let router = production_router_with_persistence_and_mock_peer(
            Some(auth_config(CookieTransport::LoopbackHttp)),
            Some(db.clone()),
            Some(keys.clone()),
            clock,
            "127.0.0.1:3010".parse().unwrap(),
        );
        let login_res = login(&router, PASSWORD).await;
        assert_eq!(login_res.status(), StatusCode::OK);
        let cookie = cookie_from(&login_res);
        let csrf = csrf_for(&router, &cookie).await;

        // Settings GET projects boolean only; PATCH rejects raw mitm fields and updates safely.
        let settings_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/settings")
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(settings_res.status(), StatusCode::OK);
        let settings_body = response_json(settings_res).await;
        assert_eq!(settings_body["mitmSudoConfigured"], true);
        assert!(settings_body.get("mitmSudoEncrypted").is_none());

        let bad_patch = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PATCH)
                    .uri("/api/settings")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("origin", ORIGIN_VALUE)
                    .header("sec-fetch-site", "same-origin")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"mitmSudoEncrypted":"forged"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_patch.status(), StatusCode::BAD_REQUEST);

        // Database GET export rejects anonymous, missing reauth, CLI-only without session,
        // wrong/duplicate/mixed reauth, and succeeds with session + valid CLI token or password.
        for req in [
            Request::builder()
                .uri("/api/settings/database")
                .body(Body::empty())
                .unwrap(),
            Request::builder()
                .uri("/api/settings/database")
                .header(CLI_TOKEN_HEADER, CLI_TOKEN)
                .body(Body::empty())
                .unwrap(),
            Request::builder()
                .uri("/api/settings/database")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
            Request::builder()
                .uri("/api/settings/database")
                .header("cookie", &cookie)
                .header(CLI_TOKEN_HEADER, "")
                .body(Body::empty())
                .unwrap(),
            Request::builder()
                .uri("/api/settings/database")
                .header("cookie", &cookie)
                .header(CLI_TOKEN_HEADER, "wrong-cli-token")
                .body(Body::empty())
                .unwrap(),
            Request::builder()
                .uri("/api/settings/database")
                .header("cookie", &cookie)
                .header(CLI_TOKEN_HEADER, CLI_TOKEN)
                .header(CLI_TOKEN_HEADER, CLI_TOKEN)
                .body(Body::empty())
                .unwrap(),
            Request::builder()
                .uri("/api/settings/database")
                .header("cookie", &cookie)
                .header(CLI_TOKEN_HEADER, CLI_TOKEN)
                .header(REAUTH_PASSWORD_HEADER, PASSWORD)
                .body(Body::empty())
                .unwrap(),
        ] {
            let res = router.clone().oneshot(req).await.unwrap();
            assert_eq!(res.status(), StatusCode::UNAUTHORIZED);
        }

        let export_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/settings/database")
                    .header("cookie", &cookie)
                    .header(CLI_TOKEN_HEADER, CLI_TOKEN)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(export_res.status(), StatusCode::OK);
        let exported = response_json(export_res).await;
        let export_text = serde_json::to_string(&exported).unwrap();
        assert!(!export_text.contains("issued-secret-api-key"));
        assert!(!export_text.contains("iv:tag:secret"));
        assert!(!export_text.contains("mitmSudoEncrypted"));

        // POST import requires CSRF and re-auth BEFORE body parsing.
        let malformed_no_reauth = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/settings/database")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("origin", ORIGIN_VALUE)
                    .header("sec-fetch-site", "same-origin")
                    .header("content-type", "text/plain")
                    .body(Body::from("{"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(malformed_no_reauth.status(), StatusCode::UNAUTHORIZED);

        // Tampered export fails atomically and leaves live DB unchanged.
        let mut tampered = exported.clone();
        tampered["apiKeys"][0]["key"] = Value::String("rtxe:v1:00000001:deadbeef".to_owned());
        let tampered_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/settings/database")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("origin", ORIGIN_VALUE)
                    .header("sec-fetch-site", "same-origin")
                    .header(REAUTH_PASSWORD_HEADER, PASSWORD)
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&tampered).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(tampered_res.status(), StatusCode::BAD_REQUEST);

        // Tampered providerConnection ciphertext also returns 400 (not 503) and leaves DB unchanged.
        let mut tampered_conn = exported.clone();
        tampered_conn["providerConnections"] = json!([{
            "id": "c-bad",
            "provider": "openai",
            "authType": "apikey",
            "name": "bad",
            "data": {"apiKey": "rtxe:v1:00000001:deadbeef"},
            "createdAt": "2026-12-09T00:00:00Z",
            "updatedAt": "2026-12-09T00:00:00Z"
        }]);
        let tampered_conn_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/settings/database")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("origin", ORIGIN_VALUE)
                    .header("sec-fetch-site", "same-origin")
                    .header(REAUTH_PASSWORD_HEADER, PASSWORD)
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&tampered_conn).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(tampered_conn_res.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            db.get_api_key_decrypted(keys.as_ref(), "k1", false)
                .await
                .unwrap()
                .as_deref(),
            Some("issued-secret-api-key")
        );

        // Valid POST import succeeds and preserves target mitmSudoConfigured.
        let import_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/settings/database")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("origin", ORIGIN_VALUE)
                    .header("sec-fetch-site", "same-origin")
                    .header(CLI_TOKEN_HEADER, CLI_TOKEN)
                    .header("content-type", "application/json")
                    .body(Body::from(serde_json::to_vec(&exported).unwrap()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(import_res.status(), StatusCode::OK);
        let settings_after = db.get_settings_projected().await.unwrap();
        assert_eq!(settings_after["mitmSudoConfigured"], true);

        // Alias persists durably via SQLite.
        let put_alias = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::PUT)
                    .uri("/api/models/alias")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("origin", ORIGIN_VALUE)
                    .header("sec-fetch-site", "same-origin")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"alias":"fast","model":"model-a"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(put_alias.status(), StatusCode::OK);
        assert_eq!(
            db.get_alias("fast").await.unwrap().as_deref(),
            Some("model-a")
        );

        db.close().await;
        let _ = std::fs::remove_dir_all(&root);
    }
}
