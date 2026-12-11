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
    body::{Body, to_bytes},
    extract::{ConnectInfo, FromRequestParts, Path, Request, State},
    http::{
        HeaderMap, HeaderValue, StatusCode,
        header::{
            AUTHORIZATION, CACHE_CONTROL, CONNECTION, CONTENT_TYPE, COOKIE, ORIGIN, RETRY_AFTER,
            SET_COOKIE,
        },
    },
    response::{IntoResponse, Response},
    routing::{delete, get, patch, post, put},
};
use bytes::Bytes;
use serde_json::{Map, Value, json};
use tokio::sync::Semaphore;
use tokio_stream::wrappers::ReceiverStream;

use crate::{
    auth::{AuthConfig, CsrfToken, MAX_SECRET_BYTES, SessionClaims},
    db::{
        ApiKeyAccessRecord, ApiKeyInput, ComboInput, ComboRecord, Database, DbError, PricingRate,
        ProviderConnectionInput, ProviderConnectionRecord, ProviderNodeInput, ProviderNodeRecord,
        ProxyPoolInput, ProxyPoolRecord, UsageRecordInput,
    },
    keys::{ExternalKeyProvider, KeyError},
    outbound::{
        OutboundByteStream, OutboundClient, OutboundError, OutboundProxyConfig, OutboundRequest,
        PinnedTarget, SystemDnsResolver,
    },
    routes,
    storage::{preserve_missing_sensitive_json_fields, redact_sensitive_json_fields},
    stream::{SseLineParser, collect_sse_frames},
    translate::{
        FormatLabel, StreamTranslatorState, aggregate_sse_to_client_json, extract_usage_tokens,
        render_json_as_sse_frames, translate_request, translate_response, translate_sse_event,
    },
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
static NEXT_REQUEST_DETAIL_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

fn next_detail_id(prefix: &str, now_secs: u64) -> String {
    let seq = NEXT_REQUEST_DETAIL_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    format!("{prefix}-{now_secs}-{seq}")
}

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
    Forbidden,
    InvalidInput,
    TooLarge,
    Limited,
    NotFound,
    BadGateway,
    GatewayTimeout,
}

impl ApiError {
    pub fn status(self) -> StatusCode {
        match self {
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::Denied => StatusCode::UNAUTHORIZED,
            Self::Forbidden => StatusCode::FORBIDDEN,
            Self::InvalidInput => StatusCode::BAD_REQUEST,
            Self::TooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::Limited => StatusCode::TOO_MANY_REQUESTS,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::BadGateway => StatusCode::BAD_GATEWAY,
            Self::GatewayTimeout => StatusCode::GATEWAY_TIMEOUT,
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        let message = match self {
            Self::Unavailable => "dashboard auth unavailable",
            Self::Denied => "dashboard auth denied",
            Self::Forbidden => "model access denied",
            Self::InvalidInput => "invalid request",
            Self::TooLarge => "request too large",
            Self::Limited => "request limited",
            Self::NotFound => "alias not found",
            Self::BadGateway => "upstream request failed",
            Self::GatewayTimeout => "upstream request timed out",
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

async fn optional_request_json(request: Request) -> Result<Option<Value>, ApiError> {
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
        .route(routes::DASHBOARD_CHAT_COMPLETIONS, post(chat_route))
        .route(routes::MODELS_ALIAS, put(alias_put_route))
        .route(routes::MODELS_ALIAS_BY_NAME, get(alias_get_route))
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

#[derive(Clone, Copy)]
struct RefreshEntry {
    family_id: [u8; 16],
    expires_at: u64,
}

#[derive(Default)]
struct RefreshState {
    active_refresh: HashMap<[u8; 16], RefreshEntry>,
    session_families: HashMap<[u8; 16], [u8; 16]>,
}

#[derive(Clone)]
struct ProductionState {
    config: Option<Arc<AuthConfig>>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    outbound: Arc<OutboundClient>,
    aliases: AliasService,
    clock: Arc<dyn Clock>,
    active: Arc<Mutex<HashMap<[u8; 16], u64>>>,
    refresh_state: Arc<Mutex<RefreshState>>,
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
    let outbound = Arc::new(
        OutboundClient::new(Arc::new(SystemDnsResolver)).expect("valid TLS client configuration"),
    );
    production_state_with_outbound(config, db, keys, outbound, clock)
}

fn production_state_with_outbound(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    outbound: Arc<OutboundClient>,
    clock: Arc<dyn Clock>,
) -> ProductionState {
    ProductionState {
        config: config.map(Arc::new),
        db,
        keys,
        outbound,
        aliases: AliasService::new(),
        clock,
        active: Arc::new(Mutex::new(HashMap::new())),
        refresh_state: Arc::new(Mutex::new(RefreshState::default())),
        limiter: Arc::new(Mutex::new(HashMap::new())),
        peer_login_locks: Arc::new(Mutex::new(HashMap::new())),
        blocking: Arc::new(Semaphore::new(PBKDF2_MAX_CONCURRENCY)),
    }
}

fn production_router_from_state(state: ProductionState) -> Router {
    Router::new()
        .route(routes::API_HEALTH, get(health_route))
        .route(routes::SETTINGS_REQUIRE_LOGIN, get(require_login_route))
        .route(routes::AUTH_LOGIN, post(login_route))
        .route(routes::AUTH_SESSION, get(session_route))
        .route(routes::AUTH_REFRESH, post(refresh_route))
        .route(routes::AUTH_CSRF, get(csrf_route))
        .route(routes::AUTH_LOGOUT, post(logout_route))
        .route(
            routes::DASHBOARD_CHAT_COMPLETIONS,
            post(production_chat_route),
        )
        .route(routes::MODELS, get(models_get_route))
        .route(routes::MODELS, put(production_alias_put_route))
        .route(routes::MODELS_ALIAS, put(production_alias_put_route))
        .route(routes::MODELS_ALIAS, delete(production_alias_delete_route))
        .route(
            routes::MODELS_ALIAS_BY_NAME,
            get(production_alias_get_route).delete(production_alias_delete_path_route),
        )
        .route(routes::SETTINGS, get(settings_get_route))
        .route(routes::SETTINGS, patch(settings_patch_route))
        .route(routes::SETTINGS_DATABASE, get(database_export_route))
        .route(routes::SETTINGS_DATABASE, post(database_import_route))
        .route(routes::PROVIDERS, get(providers_get_route))
        .route(routes::PROVIDERS, post(providers_post_route))
        .route(
            routes::PROVIDER_BY_ID,
            get(providers_get_id_route)
                .put(providers_put_id_route)
                .delete(providers_delete_id_route),
        )
        .route(routes::PROVIDER_NODES, get(provider_nodes_get_route))
        .route(routes::PROVIDER_NODES, post(provider_nodes_post_route))
        .route(
            routes::PROVIDER_NODE_BY_ID,
            put(provider_nodes_put_id_route).delete(provider_nodes_delete_id_route),
        )
        .route(
            routes::PROVIDER_NODES_VALIDATE,
            post(provider_nodes_validate_route),
        )
        .route(routes::PROVIDERS_VALIDATE, post(providers_validate_route))
        .route(routes::PROXY_POOLS, get(proxy_pools_get_route))
        .route(routes::PROXY_POOLS, post(proxy_pools_post_route))
        .route(
            routes::PROXY_POOL_BY_ID,
            get(proxy_pools_get_id_route)
                .put(proxy_pools_put_id_route)
                .delete(proxy_pools_delete_id_route),
        )
        .route(routes::PROXY_POOL_TEST, post(proxy_pools_test_id_route))
        .route(
            routes::PRICING,
            get(pricing_get_route)
                .patch(pricing_patch_route)
                .delete(pricing_delete_route),
        )
        .route(routes::V1_ROOT, get(v1_root_route))
        .route(routes::API_V1_ROOT, get(v1_root_route))
        .route(routes::V1_CHAT_COMPLETIONS, post(v1_chat_completions_route))
        .route(
            routes::API_V1_CHAT_COMPLETIONS,
            post(v1_chat_completions_route),
        )
        .route(routes::V1_MESSAGES, post(v1_messages_route))
        .route(routes::API_V1_MESSAGES, post(v1_messages_route))
        .route(
            routes::V1_MESSAGES_COUNT_TOKENS,
            post(v1_messages_count_tokens_route),
        )
        .route(
            routes::API_V1_MESSAGES_COUNT_TOKENS,
            post(v1_messages_count_tokens_route),
        )
        .route(routes::V1_RESPONSES, post(v1_responses_route))
        .route(routes::API_V1_RESPONSES, post(v1_responses_route))
        .route(
            routes::V1_RESPONSES_COMPACT,
            post(v1_responses_compact_route),
        )
        .route(
            routes::API_V1_RESPONSES_COMPACT,
            post(v1_responses_compact_route),
        )
        .route(routes::V1_MODELS, get(v1_models_route))
        .route(routes::API_V1_MODELS, get(v1_models_route))
        .route(routes::V1_MODELS_INFO, get(v1_models_info_route))
        .route(routes::API_V1_MODELS_INFO, get(v1_models_info_route))
        .route(routes::V1BETA_MODELS, get(v1beta_models_route))
        .route(routes::API_V1BETA_MODELS, get(v1beta_models_route))
        .route(routes::V1_WEB_FETCH, post(v1_web_fetch_route))
        .route(routes::API_V1_WEB_FETCH, post(v1_web_fetch_route))
        .route(routes::USAGE, get(usage_get_route))
        .route(routes::USAGE_STATS, get(usage_stats_route))
        .route(routes::USAGE_HISTORY, get(usage_history_route))
        .route(
            routes::USAGE_REQUEST_DETAILS,
            get(usage_request_details_route),
        )
        .route(routes::COMBOS, get(combos_get_route))
        .route(routes::COMBOS, post(combos_post_route))
        .route(
            routes::COMBO_BY_ID,
            get(combos_get_id_route)
                .put(combos_put_id_route)
                .delete(combos_delete_id_route),
        )
        .route(routes::API_KEYS, get(api_keys_get_route))
        .route(routes::API_KEYS, post(api_keys_post_route))
        .route(routes::KEYS, get(api_keys_get_route))
        .route(routes::KEYS, post(api_keys_post_route))
        .route(
            routes::KEY_BY_ID,
            get(api_keys_get_id_route)
                .put(api_keys_put_id_route)
                .delete(api_keys_delete_id_route),
        )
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

pub fn production_router_with_outbound(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    outbound: Arc<OutboundClient>,
    clock: Arc<dyn Clock>,
) -> Router {
    production_router_from_state(production_state_with_outbound(
        config, db, keys, outbound, clock,
    ))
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

fn clear_both_auth_cookies(config: &AuthConfig, headers: &mut HeaderMap) {
    if let Ok(value) = HeaderValue::from_str(&config.clear_session_cookie()) {
        headers.append(SET_COOKIE, value);
    }
    if let Ok(value) = HeaderValue::from_str(&config.clear_refresh_cookie()) {
        headers.append(SET_COOKIE, value);
    }
}

fn clear_all_cookies_on_denied(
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
            clear_both_auth_cookies(config, response.headers_mut());
        }
    }
    response
}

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

async fn refresh_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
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
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let value = match request_json(request).await {
        Ok(val) => val,
        Err(error) => return error.into_response(),
    };
    let Some(obj) = value.as_object() else {
        return ApiError::InvalidInput.into_response();
    };
    if !obj.contains_key("messages") {
        // Synthetic dashboard smoke payload (`{requireLogin, modelAlias}`) stays fail-closed 503 when unconfigured.
        return ApiError::Unavailable.into_response();
    }
    execute_gateway_chat(
        &state,
        &db,
        keys.as_ref(),
        None,
        FormatLabel::OpenAi,
        &headers,
        value,
        routes::DASHBOARD_CHAT_COMPLETIONS,
    )
    .await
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

fn map_outbound_error(error: OutboundError) -> ApiError {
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

fn provider_node_json(record: ProviderNodeRecord) -> Value {
    let mut data = record.data;
    redact_sensitive_json_fields(&mut data);
    json!({
        "id": record.id,
        "type": record.node_type,
        "name": record.name,
        "data": data,
        "createdAt": record.created_at,
        "updatedAt": record.updated_at,
    })
}

async fn upsert_provider_node_request(
    state: &ProductionState,
    db: &Database,
    path_id: Option<&str>,
    value: Value,
) -> Result<Value, ApiError> {
    let object = value.as_object().ok_or(ApiError::InvalidInput)?;
    let id = match path_id {
        Some(id) => id.to_owned(),
        None => req_json_str(object, "id")?.to_owned(),
    };
    let existing = if path_id.is_some() {
        Some(
            db.get_provider_node(&id)
                .await
                .map_err(map_db_error)?
                .ok_or(ApiError::NotFound)?,
        )
    } else {
        None
    };
    let node_type = req_json_str(object, "type")?.to_owned();
    let name = req_json_str(object, "name")?.to_owned();
    let data = extract_provider_node_data(object)?;

    let base_url = data
        .get("baseUrl")
        .and_then(Value::as_str)
        .ok_or(ApiError::InvalidInput)?;
    state
        .outbound
        .validate_target(base_url)
        .await
        .map_err(map_outbound_error)?;
    validate_outbound_data_urls(&state.outbound, &data).await?;

    let (_, now) = format_epoch_utc(state.clock.now());
    let created_at = existing
        .map(|rec| rec.created_at)
        .unwrap_or_else(|| now.clone());
    db.upsert_provider_node(&ProviderNodeInput {
        id: id.clone(),
        node_type,
        name,
        data,
        created_at,
        updated_at: now,
    })
    .await
    .map_err(map_db_error)?;
    let saved = db
        .get_provider_node(&id)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    Ok(provider_node_json(saved))
}

async fn provider_nodes_get_route(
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
    match db.list_provider_nodes().await {
        Ok(nodes) => {
            let encoded: Vec<Value> = nodes.into_iter().map(provider_node_json).collect();
            (StatusCode::OK, Json(json!({ "nodes": encoded }))).into_response()
        }
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn provider_nodes_post_route(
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
        let node = upsert_provider_node_request(&state, &db, None, value).await?;
        Ok::<Response, ApiError>(
            (StatusCode::CREATED, Json(json!({ "node": node }))).into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn provider_nodes_validate_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    validate_outbound_endpoint_route(state, headers, request).await
}

async fn providers_validate_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    validate_outbound_endpoint_route(state, headers, request).await
}

async fn validate_outbound_endpoint_route(
    state: ProductionState,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let value = request_json(request).await?;
        let object = value.as_object().ok_or(ApiError::InvalidInput)?;
        let (target, extra_headers) =
            resolve_validation_target(&state, &db, keys.as_ref(), object).await?;
        let target_url = target.url.to_string();
        let response = state
            .outbound
            .execute_pinned(
                target,
                OutboundRequest::get(target_url).with_headers(extra_headers),
            )
            .await
            .map_err(map_outbound_error)?;
        Ok::<Response, ApiError>(
            (
                StatusCode::OK,
                Json(json!({
                    "valid": response.status.is_success(),
                    "status": response.status.as_u16(),
                })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn resolve_validation_target(
    state: &ProductionState,
    db: &Database,
    keys: &dyn ExternalKeyProvider,
    object: &Map<String, Value>,
) -> Result<(PinnedTarget, Vec<(String, String)>), ApiError> {
    let node_id = opt_json_non_empty_str(object, "nodeId")?;
    let connection_id = opt_json_non_empty_str(object, "connectionId")?;
    let direct_base_url = opt_json_non_empty_str(object, "baseUrl")?;
    let direct_url = opt_json_non_empty_str(object, "url")?;

    let source_count = usize::from(node_id.is_some())
        + usize::from(connection_id.is_some())
        + usize::from(direct_base_url.is_some())
        + usize::from(direct_url.is_some());
    if source_count != 1 {
        return Err(ApiError::InvalidInput);
    }

    let mut request_headers = Vec::new();
    let target_url = if let Some(id) = node_id {
        let node = db
            .get_provider_node(id)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        let node_obj = node.data.as_object().ok_or(ApiError::InvalidInput)?;
        if let Some(proxy_url) = opt_json_non_empty_str(node_obj, "proxyUrl")? {
            state
                .outbound
                .validate_target(proxy_url)
                .await
                .map_err(map_outbound_error)?;
        }
        req_json_str(node_obj, "baseUrl")?.to_owned()
    } else if let Some(id) = connection_id {
        let conn = db
            .get_provider_connection_decrypted(keys, id, false)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        let conn_obj = conn.data.as_object().ok_or(ApiError::InvalidInput)?;
        if let Some(proxy_url) = opt_json_non_empty_str(conn_obj, "proxyUrl")? {
            state
                .outbound
                .validate_target(proxy_url)
                .await
                .map_err(map_outbound_error)?;
        }
        if let Some(api_key) = opt_json_non_empty_str(conn_obj, "apiKey")? {
            request_headers.push(("Authorization".to_owned(), format!("Bearer {api_key}")));
        }
        opt_json_non_empty_str(conn_obj, "baseUrl")?
            .or(opt_json_non_empty_str(conn_obj, "url")?)
            .ok_or(ApiError::InvalidInput)?
            .to_owned()
    } else {
        direct_base_url
            .or(direct_url)
            .ok_or(ApiError::InvalidInput)?
            .to_owned()
    };

    if let Some(api_key) = opt_json_non_empty_str(object, "apiKey")? {
        request_headers.retain(|(k, _)| !k.eq_ignore_ascii_case("authorization"));
        request_headers.push(("Authorization".to_owned(), format!("Bearer {api_key}")));
    }

    let pinned_target = state
        .outbound
        .validate_target(&target_url)
        .await
        .map_err(map_outbound_error)?;

    Ok((pinned_target, request_headers))
}

fn req_json_str<'a>(object: &'a Map<String, Value>, key: &str) -> Result<&'a str, ApiError> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or(ApiError::InvalidInput)
}

fn opt_json_non_empty_str<'a>(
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

fn extract_provider_node_data(object: &Map<String, Value>) -> Result<Value, ApiError> {
    if let Some(data) = object.get("data") {
        if !data.is_object() {
            return Err(ApiError::InvalidInput);
        }
        return Ok(data.clone());
    }
    let base_url = req_json_str(object, "baseUrl")?;
    Ok(json!({ "baseUrl": base_url }))
}

async fn authenticate_v1_api_key(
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

async fn v1_chat_completions_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    v1_dispatch_route(
        state,
        headers,
        request,
        FormatLabel::OpenAi,
        routes::V1_CHAT_COMPLETIONS,
    )
    .await
}

async fn v1_messages_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    v1_dispatch_route(
        state,
        headers,
        request,
        FormatLabel::Claude,
        routes::V1_MESSAGES,
    )
    .await
}

async fn v1_responses_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    v1_dispatch_route(
        state,
        headers,
        request,
        FormatLabel::OpenAiResponses,
        routes::V1_RESPONSES,
    )
    .await
}

async fn v1_dispatch_route(
    state: ProductionState,
    headers: HeaderMap,
    request: Request,
    client_format: FormatLabel,
    endpoint: &'static str,
) -> Response {
    let (db, keys, key_record) = match authenticate_v1_api_key(&state, &headers).await {
        Ok(tuple) => tuple,
        Err(error) => return error.into_response(),
    };
    let body = match request_json(request).await {
        Ok(val) => val,
        Err(error) => return error.into_response(),
    };
    execute_gateway_chat(
        &state,
        &db,
        keys.as_ref(),
        Some(&key_record),
        client_format,
        &headers,
        body,
        endpoint,
    )
    .await
}

async fn v1_models_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
    let (db, _, key_record) = match authenticate_v1_api_key(&state, &headers).await {
        Ok(tuple) => tuple,
        Err(error) => return error.into_response(),
    };
    let models = match db.list_available_model_ids().await {
        Ok(list) => list,
        Err(error) => return map_db_error(error).into_response(),
    };
    let data: Vec<Value> = models
        .into_iter()
        .filter(|id| key_record.allows_model(id))
        .map(|id| json!({ "id": id, "object": "model" }))
        .collect();
    (
        StatusCode::OK,
        Json(json!({ "object": "list", "data": data })),
    )
        .into_response()
}

fn usage_history_json(h: crate::db::UsageHistoryRecord) -> Value {
    json!({
        "id": h.id,
        "timestamp": h.timestamp,
        "provider": h.provider,
        "model": h.model,
        "connectionId": h.connection_id,
        "apiKeyId": h.api_key_id,
        "endpoint": h.endpoint,
        "promptTokens": h.prompt_tokens,
        "completionTokens": h.completion_tokens,
        "cost": h.cost,
    })
}

async fn usage_get_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.query_usage_summary().await {
        Ok(summary) => {
            let daily: Vec<Value> = summary
                .daily
                .into_iter()
                .map(|d| json!({ "dateKey": d.date_key, "data": d.data }))
                .collect();
            let history: Vec<Value> = summary
                .history
                .into_iter()
                .map(usage_history_json)
                .collect();
            (
                StatusCode::OK,
                Json(json!({
                    "totalRequests": summary.total_requests,
                    "totalPromptTokens": summary.total_prompt_tokens,
                    "totalCompletionTokens": summary.total_completion_tokens,
                    "totalCost": summary.total_cost,
                    "daily": daily,
                    "history": history,
                })),
            )
                .into_response()
        }
        Err(error) => map_db_error(error).into_response(),
    }
}

fn pricing_map_json(rates: &BTreeMap<String, PricingRate>) -> Value {
    let mut map = Map::new();
    for (model, rate) in rates {
        map.insert(
            model.clone(),
            json!({ "input": rate.input, "output": rate.output }),
        );
    }
    Value::Object(map)
}

async fn pricing_get_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.list_pricing().await {
        Ok((effective, overrides)) => (
            StatusCode::OK,
            Json(json!({
                "rates": pricing_map_json(&effective),
                "overrides": pricing_map_json(&overrides),
            })),
        )
            .into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn pricing_patch_route(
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
        let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
        let updates = match obj.get("rates") {
            Some(Value::Object(inner)) if obj.len() == 1 => inner,
            _ => obj,
        };
        db.patch_pricing(updates).await.map_err(map_db_error)?;
        let (effective, overrides) = db.list_pricing().await.map_err(map_db_error)?;
        Ok::<Response, ApiError>(
            (
                StatusCode::OK,
                Json(json!({
                    "rates": pricing_map_json(&effective),
                    "overrides": pricing_map_json(&overrides),
                })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn pricing_delete_route(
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
    let query_model = request.uri().query().and_then(|q| {
        url::form_urlencoded::parse(q.as_bytes())
            .find(|(k, _)| k == "model")
            .map(|(_, v)| v.into_owned())
    });
    let result = async {
        let model = if let Some(m) = query_model {
            Some(m)
        } else if let Some(value) = optional_request_json(request).await? {
            let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
            obj.get("model")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
        } else {
            None
        };
        let deleted = db
            .delete_pricing(model.as_deref())
            .await
            .map_err(map_db_error)?;
        let (effective, overrides) = db.list_pricing().await.map_err(map_db_error)?;
        Ok::<Response, ApiError>(
            (
                StatusCode::OK,
                Json(json!({
                    "deleted": deleted,
                    "rates": pricing_map_json(&effective),
                    "overrides": pricing_map_json(&overrides),
                })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn combos_get_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.list_combos().await {
        Ok(combos) => {
            let list: Vec<Value> = combos.into_iter().map(combo_json).collect();
            (StatusCode::OK, Json(json!({ "combos": list }))).into_response()
        }
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn combos_post_route(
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
        let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
        let id = req_json_str(obj, "id")?.to_owned();
        let name = req_json_str(obj, "name")?.to_owned();
        let kind = obj
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("fallback")
            .to_owned();
        let models = obj.get("models").cloned().ok_or(ApiError::InvalidInput)?;
        if !models.is_array() {
            return Err(ApiError::InvalidInput);
        }
        let (_, timestamp) = format_epoch_utc(state.clock.now());
        db.upsert_combo(&ComboInput {
            id: id.clone(),
            name,
            kind,
            models,
            created_at: timestamp.clone(),
            updated_at: timestamp,
        })
        .await
        .map_err(map_db_error)?;
        let saved = db
            .get_combo(&id)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        Ok::<Response, ApiError>(
            (
                StatusCode::CREATED,
                Json(json!({ "combo": combo_json(saved) })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn api_keys_get_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.list_api_key_metadata().await {
        Ok(keys) => (StatusCode::OK, Json(json!({ "apiKeys": keys }))).into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn api_keys_post_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let value = request_json(request).await?;
        let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
        let id = req_json_str(obj, "id")?.to_owned();
        let name = req_json_str(obj, "name")?.to_owned();
        let plaintext_key = obj
            .get("plaintextKey")
            .or_else(|| obj.get("key"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .ok_or(ApiError::InvalidInput)?
            .to_owned();
        let is_active = obj.get("isActive").and_then(Value::as_bool).unwrap_or(true);
        let access_restricted = obj
            .get("accessRestricted")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let access_allow = parse_access_allow(obj.get("accessAllow"))?;
        let (_, timestamp) = format_epoch_utc(state.clock.now());
        db.upsert_api_key(
            keys.as_ref(),
            &ApiKeyInput {
                id: id.clone(),
                plaintext_key,
                name: name.clone(),
                machine_id: None,
                is_active,
                created_at: timestamp.clone(),
                access_restricted,
                access_allow: access_allow.clone(),
            },
        )
        .await
        .map_err(map_db_error)?;
        Ok::<Response, ApiError>(
            (
                StatusCode::CREATED,
                Json(json!({
                    "apiKey": {
                        "id": id,
                        "name": name,
                        "isActive": is_active,
                        "accessRestricted": access_restricted,
                        "accessAllow": access_allow,
                        "createdAt": timestamp,
                    }
                })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

fn parse_access_allow(value: Option<&Value>) -> Result<Option<String>, ApiError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(Value::Array(arr)) => serde_json::to_string(arr)
            .map(Some)
            .map_err(|_| ApiError::InvalidInput),
        _ => Err(ApiError::InvalidInput),
    }
}

async fn health_route() -> Response {
    StatusCode::NO_CONTENT.into_response()
}

async fn require_login_route() -> Response {
    (StatusCode::OK, Json(json!({ "requireLogin": true }))).into_response()
}

async fn models_get_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let aliases = match db.list_aliases().await {
        Ok(items) => items,
        Err(error) => return map_db_error(error).into_response(),
    };
    let models = match db.list_available_model_ids().await {
        Ok(items) => items,
        Err(error) => return map_db_error(error).into_response(),
    };
    let alias_map: Map<String, Value> = aliases
        .into_iter()
        .map(|(alias, model)| (alias, Value::String(model)))
        .collect();
    (
        StatusCode::OK,
        Json(json!({
            "aliases": Value::Object(alias_map),
            "models": models,
        })),
    )
        .into_response()
}

async fn delete_alias_by_name(state: &ProductionState, alias: &str) -> Response {
    let Some(db) = state.db.as_ref() else {
        return ApiError::Unavailable.into_response();
    };
    match db.delete_alias(alias).await {
        Ok(true) => (
            StatusCode::OK,
            Json(json!({ "deleted": true, "alias": alias })),
        )
            .into_response(),
        Ok(false) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn production_alias_delete_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let query_alias = request.uri().query().and_then(|q| {
        url::form_urlencoded::parse(q.as_bytes())
            .find(|(k, _)| k == "alias")
            .map(|(_, v)| v.into_owned())
    });
    let alias = if let Some(a) = query_alias {
        a
    } else {
        let value = match request_json(request).await {
            Ok(val) => val,
            Err(error) => return error.into_response(),
        };
        let Some(alias) = value
            .as_object()
            .and_then(|obj| obj.get("alias"))
            .and_then(Value::as_str)
            .map(str::to_owned)
        else {
            return ApiError::InvalidInput.into_response();
        };
        alias
    };
    delete_alias_by_name(&state, &alias).await
}

async fn production_alias_delete_path_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(alias): Path<String>,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    delete_alias_by_name(&state, &alias).await
}

async fn v1_root_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
    if let Err(error) = authenticate_v1_api_key(&state, &headers).await {
        return error.into_response();
    }
    (
        StatusCode::OK,
        Json(json!({
            "object": "gateway",
            "status": "ok",
            "endpoints": routes::V1_ADVERTISED_ENDPOINTS
        })),
    )
        .into_response()
}

async fn v1_messages_count_tokens_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authenticate_v1_api_key(&state, &headers).await {
        return error.into_response();
    }
    if let Err(error) = require_json(request.headers()) {
        return error.into_response();
    }
    let Ok(bytes) = to_bytes(request.into_body(), MAX_BODY_BYTES).await else {
        return ApiError::InvalidInput.into_response();
    };
    let Ok(value) = serde_json::from_slice::<Value>(&bytes) else {
        return ApiError::InvalidInput.into_response();
    };
    if !value.is_object() {
        return ApiError::InvalidInput.into_response();
    }
    let char_count = std::str::from_utf8(&bytes)
        .map(|s| s.chars().count())
        .unwrap_or(bytes.len());
    let input_tokens = char_count.div_ceil(4);
    (
        StatusCode::OK,
        Json(json!({ "input_tokens": input_tokens })),
    )
        .into_response()
}

async fn v1_responses_compact_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    let (db, keys, key_record) = match authenticate_v1_api_key(&state, &headers).await {
        Ok(tuple) => tuple,
        Err(error) => return error.into_response(),
    };
    let mut body = match request_json(request).await {
        Ok(val) => val,
        Err(error) => return error.into_response(),
    };
    let Some(obj) = body.as_object_mut() else {
        return ApiError::InvalidInput.into_response();
    };
    obj.insert("stream".to_owned(), Value::Bool(false));
    execute_gateway_chat(
        &state,
        &db,
        keys.as_ref(),
        Some(&key_record),
        FormatLabel::OpenAiResponses,
        &headers,
        body,
        routes::V1_RESPONSES_COMPACT,
    )
    .await
}

async fn filtered_models_for_api_key(
    state: &ProductionState,
    headers: &HeaderMap,
) -> Result<Vec<String>, ApiError> {
    let (db, _, key_record) = authenticate_v1_api_key(state, headers).await?;
    let models = db.list_available_model_ids().await.map_err(map_db_error)?;
    Ok(models
        .into_iter()
        .filter(|id| key_record.allows_model(id))
        .collect())
}

async fn v1_models_info_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
) -> Response {
    let models = match filtered_models_for_api_key(&state, &headers).await {
        Ok(items) => items,
        Err(error) => return error.into_response(),
    };
    let list: Vec<Value> = models
        .into_iter()
        .map(|id| json!({ "id": id, "object": "model", "owned_by": "routrix" }))
        .collect();
    (
        StatusCode::OK,
        Json(json!({ "object": "list", "models": list })),
    )
        .into_response()
}

async fn v1beta_models_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
    let models = match filtered_models_for_api_key(&state, &headers).await {
        Ok(items) => items,
        Err(error) => return error.into_response(),
    };
    let list: Vec<Value> = models
        .into_iter()
        .map(|id| json!({ "name": format!("models/{id}"), "displayName": id }))
        .collect();
    (StatusCode::OK, Json(json!({ "models": list }))).into_response()
}

async fn v1_web_fetch_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authenticate_v1_api_key(&state, &headers).await {
        return error.into_response();
    }
    let result = async {
        let value = request_json(request).await?;
        let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
        let url = req_json_str(obj, "url")?;
        let resp = state
            .outbound
            .execute(OutboundRequest::get(url).with_max_response_bytes(512 * 1024))
            .await
            .map_err(map_outbound_error)?;
        let content_type = resp
            .headers
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        Ok::<Response, ApiError>(
            (
                StatusCode::OK,
                Json(json!({
                    "status": resp.status.as_u16(),
                    "finalUrl": resp.final_url,
                    "contentType": content_type,
                    "body": String::from_utf8_lossy(&resp.body).into_owned(),
                })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn validate_outbound_data_urls(
    outbound: &OutboundClient,
    data: &Value,
) -> Result<(), ApiError> {
    let mut urls = Vec::new();
    crate::db::collect_outbound_url_strings(data, &mut urls).map_err(map_db_error)?;
    for url in urls {
        outbound
            .validate_target(&url)
            .await
            .map_err(map_outbound_error)?;
    }
    Ok(())
}

fn provider_connection_json(record: ProviderConnectionRecord) -> Value {
    let mut data = record.data;
    redact_sensitive_json_fields(&mut data);
    json!({
        "id": record.id,
        "provider": record.provider,
        "authType": record.auth_type,
        "name": record.name,
        "email": record.email,
        "priority": record.priority,
        "isActive": record.is_active,
        "data": data,
        "createdAt": record.created_at,
        "updatedAt": record.updated_at,
    })
}

fn proxy_pool_json(record: ProxyPoolRecord) -> Value {
    let mut data = record.data;
    redact_sensitive_json_fields(&mut data);
    json!({
        "id": record.id,
        "isActive": record.is_active,
        "testStatus": record.test_status,
        "data": data,
        "createdAt": record.created_at,
        "updatedAt": record.updated_at,
    })
}

fn combo_json(record: ComboRecord) -> Value {
    json!({
        "id": record.id,
        "name": record.name,
        "kind": record.kind,
        "models": record.models,
        "createdAt": record.created_at,
        "updatedAt": record.updated_at,
    })
}

async fn providers_get_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.list_provider_connections_redacted().await {
        Ok(items) => {
            let connections: Vec<Value> = items.into_iter().map(provider_connection_json).collect();
            (StatusCode::OK, Json(json!({ "connections": connections }))).into_response()
        }
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn upsert_provider_connection_request(
    state: &ProductionState,
    db: &Database,
    keys: &dyn ExternalKeyProvider,
    path_id: Option<&str>,
    value: Value,
) -> Result<Value, ApiError> {
    let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
    let id = match path_id {
        Some(id) => id.to_owned(),
        None => req_json_str(obj, "id")?.to_owned(),
    };
    let (existing, existing_raw) = if path_id.is_some() {
        let rec = db
            .get_provider_connection_redacted(&id)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        let raw = db
            .get_provider_connection_raw_data(&id)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        (Some(rec), Some(raw))
    } else {
        (None, None)
    };
    let provider = req_json_str(obj, "provider")?.to_owned();
    let auth_type = obj
        .get("authType")
        .and_then(Value::as_str)
        .unwrap_or("apikey")
        .to_owned();
    let name = req_json_str(obj, "name")?.to_owned();
    let email = obj.get("email").and_then(Value::as_str).map(str::to_owned);
    let priority = obj.get("priority").and_then(Value::as_i64).unwrap_or(1);
    let is_active = obj.get("isActive").and_then(Value::as_bool).unwrap_or(true);
    let data = obj.get("data").cloned().ok_or(ApiError::InvalidInput)?;
    if !data.is_object() {
        return Err(ApiError::InvalidInput);
    }
    let mut merged_for_ssrf = data.clone();
    if let Some(raw_existing) = existing_raw.as_ref() {
        preserve_missing_sensitive_json_fields(raw_existing, &mut merged_for_ssrf);
    }
    validate_outbound_data_urls(&state.outbound, &merged_for_ssrf).await?;
    let (_, now) = format_epoch_utc(state.clock.now());
    let created_at = existing
        .map(|rec| rec.created_at)
        .unwrap_or_else(|| now.clone());
    let input = ProviderConnectionInput {
        id: id.clone(),
        provider,
        auth_type,
        name,
        email,
        priority,
        is_active,
        data,
        created_at,
        updated_at: now,
    };
    db.upsert_provider_connection_with_existing(keys, &input, existing_raw.as_ref())
        .await
        .map_err(map_db_error)?;
    let saved = db
        .get_provider_connection_redacted(&id)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    Ok(provider_connection_json(saved))
}

async fn providers_post_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let value = request_json(request).await?;
        let connection =
            upsert_provider_connection_request(&state, &db, keys.as_ref(), None, value).await?;
        Ok::<Response, ApiError>(
            (
                StatusCode::CREATED,
                Json(json!({ "connection": connection })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn providers_get_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.get_provider_connection_redacted(&id).await {
        Ok(Some(rec)) => (
            StatusCode::OK,
            Json(json!({ "connection": provider_connection_json(rec) })),
        )
            .into_response(),
        Ok(None) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn providers_put_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let value = request_json(request).await?;
        let connection =
            upsert_provider_connection_request(&state, &db, keys.as_ref(), Some(&id), value)
                .await?;
        Ok::<Response, ApiError>(
            (StatusCode::OK, Json(json!({ "connection": connection }))).into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn providers_delete_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.delete_provider_connection(&id).await {
        Ok(true) => (StatusCode::OK, Json(json!({ "deleted": true, "id": id }))).into_response(),
        Ok(false) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn provider_nodes_put_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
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
        let node = upsert_provider_node_request(&state, &db, Some(&id), value).await?;
        Ok::<Response, ApiError>((StatusCode::OK, Json(json!({ "node": node }))).into_response())
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn provider_nodes_delete_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.delete_provider_node(&id).await {
        Ok(true) => (StatusCode::OK, Json(json!({ "deleted": true, "id": id }))).into_response(),
        Ok(false) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn combos_get_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.get_combo(&id).await {
        Ok(Some(combo)) => {
            (StatusCode::OK, Json(json!({ "combo": combo_json(combo) }))).into_response()
        }
        Ok(None) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn combos_put_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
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
        let existing = db
            .get_combo(&id)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
        let name = req_json_str(obj, "name")?.to_owned();
        let kind = obj
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("fallback")
            .to_owned();
        let models = obj.get("models").cloned().ok_or(ApiError::InvalidInput)?;
        if !models.is_array() {
            return Err(ApiError::InvalidInput);
        }
        let (_, now) = format_epoch_utc(state.clock.now());
        db.upsert_combo(&ComboInput {
            id: id.clone(),
            name,
            kind,
            models,
            created_at: existing.created_at,
            updated_at: now,
        })
        .await
        .map_err(map_db_error)?;
        let saved = db
            .get_combo(&id)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        Ok::<Response, ApiError>(
            (StatusCode::OK, Json(json!({ "combo": combo_json(saved) }))).into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn combos_delete_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.delete_combo(&id).await {
        Ok(true) => (StatusCode::OK, Json(json!({ "deleted": true, "id": id }))).into_response(),
        Ok(false) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn upsert_proxy_pool_request(
    state: &ProductionState,
    db: &Database,
    keys: &dyn ExternalKeyProvider,
    path_id: Option<&str>,
    value: Value,
) -> Result<Value, ApiError> {
    let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
    let id = match path_id {
        Some(id) => id.to_owned(),
        None => req_json_str(obj, "id")?.to_owned(),
    };
    let (existing, existing_raw) = if path_id.is_some() {
        let rec = db
            .get_proxy_pool(&id)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        let raw = db
            .get_proxy_pool_raw_data(&id)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        (Some(rec), Some(raw))
    } else {
        (None, None)
    };
    let is_active = obj.get("isActive").and_then(Value::as_bool).unwrap_or(true);
    let test_status = obj
        .get("testStatus")
        .and_then(Value::as_str)
        .map(str::to_owned);
    let data = obj.get("data").cloned().ok_or(ApiError::InvalidInput)?;
    if !data.is_object() {
        return Err(ApiError::InvalidInput);
    }
    let mut merged_for_ssrf = data.clone();
    if let Some(raw_existing) = existing_raw.as_ref() {
        preserve_missing_sensitive_json_fields(raw_existing, &mut merged_for_ssrf);
    }
    validate_outbound_data_urls(&state.outbound, &merged_for_ssrf).await?;
    let (_, now) = format_epoch_utc(state.clock.now());
    let created_at = existing
        .map(|rec| rec.created_at)
        .unwrap_or_else(|| now.clone());
    db.upsert_proxy_pool_with_existing(
        keys,
        &ProxyPoolInput {
            id: id.clone(),
            is_active,
            test_status,
            data,
            created_at,
            updated_at: now,
        },
        existing_raw.as_ref(),
    )
    .await
    .map_err(map_db_error)?;
    let saved = db
        .get_proxy_pool(&id)
        .await
        .map_err(map_db_error)?
        .ok_or(ApiError::NotFound)?;
    Ok(proxy_pool_json(saved))
}

async fn proxy_pools_get_route(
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
    match db.list_proxy_pools().await {
        Ok(items) => {
            let proxy_pools: Vec<Value> = items.into_iter().map(proxy_pool_json).collect();
            (StatusCode::OK, Json(json!({ "proxyPools": proxy_pools }))).into_response()
        }
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn proxy_pools_post_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let value = request_json(request).await?;
        let pool = upsert_proxy_pool_request(&state, &db, keys.as_ref(), None, value).await?;
        Ok::<Response, ApiError>(
            (StatusCode::CREATED, Json(json!({ "proxyPool": pool }))).into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn proxy_pools_get_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.get_proxy_pool(&id).await {
        Ok(Some(pool)) => (
            StatusCode::OK,
            Json(json!({ "proxyPool": proxy_pool_json(pool) })),
        )
            .into_response(),
        Ok(None) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn proxy_pools_put_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let value = request_json(request).await?;
        let pool = upsert_proxy_pool_request(&state, &db, keys.as_ref(), Some(&id), value).await?;
        Ok::<Response, ApiError>(
            (StatusCode::OK, Json(json!({ "proxyPool": pool }))).into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn proxy_pools_delete_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.delete_proxy_pool(&id).await {
        Ok(true) => (StatusCode::OK, Json(json!({ "deleted": true, "id": id }))).into_response(),
        Ok(false) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn proxy_pools_test_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    request: Request,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, keys) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    let result = async {
        let body = optional_request_json(request).await?;
        let connect_url = match body {
            Some(Value::Object(ref obj)) => {
                opt_json_non_empty_str(obj, "targetUrl")?.map(str::to_owned)
            }
            Some(_) => return Err(ApiError::InvalidInput),
            None => None,
        };
        let pool = db
            .get_proxy_pool_decrypted(keys.as_ref(), &id, false)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        let pool_obj = pool.data.as_object().ok_or(ApiError::InvalidInput)?;
        let proxy_url = pool_obj
            .get("proxyUrl")
            .or_else(|| pool_obj.get("proxy_url"))
            .or_else(|| pool_obj.get("url"))
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or(ApiError::InvalidInput)?;
        let username = opt_json_non_empty_str(pool_obj, "username")?
            .or(opt_json_non_empty_str(pool_obj, "proxyUsername")?);
        let password = opt_json_non_empty_str(pool_obj, "password")?
            .or(opt_json_non_empty_str(pool_obj, "proxyPassword")?);

        let proxy_target = state
            .outbound
            .validate_target(proxy_url)
            .await
            .map_err(map_outbound_error)?;
        let connect_target = match connect_url.as_deref() {
            Some(url) => Some(
                state
                    .outbound
                    .validate_target(url)
                    .await
                    .map_err(map_outbound_error)?,
            ),
            None => None,
        };
        let proxy_cfg = OutboundProxyConfig::with_basic_auth(proxy_target, username, password)
            .map_err(map_outbound_error)?;

        let (valid, test_status) = match state
            .outbound
            .probe_proxy(&proxy_cfg, connect_target.as_ref())
            .await
        {
            Ok(()) => (true, "ok"),
            Err(OutboundError::UnsafeUrl) => return Err(ApiError::InvalidInput),
            Err(OutboundError::Timeout) => (false, "timeout"),
            Err(OutboundError::TlsFailed) => (false, "tls_failed"),
            Err(_) => (false, "unreachable"),
        };

        let (_, now) = format_epoch_utc(state.clock.now());
        db.update_proxy_pool_test_status(&id, test_status, &now)
            .await
            .map_err(map_db_error)?;
        let saved = db
            .get_proxy_pool(&id)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;

        Ok::<Response, ApiError>(
            (
                StatusCode::OK,
                Json(json!({
                    "valid": valid,
                    "testStatus": test_status,
                    "proxyPool": proxy_pool_json(saved),
                })),
            )
                .into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn api_keys_get_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.get_api_key_metadata(&id).await {
        Ok(Some(meta)) => (StatusCode::OK, Json(json!({ "apiKey": meta }))).into_response(),
        Ok(None) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn api_keys_put_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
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
        let obj = value.as_object().ok_or(ApiError::InvalidInput)?;
        let name = match obj.get("name") {
            None => None,
            Some(Value::String(s)) => Some(s.as_str()),
            _ => return Err(ApiError::InvalidInput),
        };
        let is_active = match obj.get("isActive") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            _ => return Err(ApiError::InvalidInput),
        };
        let access_restricted = match obj.get("accessRestricted") {
            None => None,
            Some(Value::Bool(b)) => Some(*b),
            _ => return Err(ApiError::InvalidInput),
        };
        let access_allow_owned = if obj.contains_key("accessAllow") {
            Some(parse_access_allow(obj.get("accessAllow"))?)
        } else {
            None
        };
        let access_allow_ref = access_allow_owned.as_ref().map(|inner| inner.as_deref());
        let updated = db
            .update_api_key_metadata(&id, name, is_active, access_restricted, access_allow_ref)
            .await
            .map_err(map_db_error)?
            .ok_or(ApiError::NotFound)?;
        Ok::<Response, ApiError>(
            (StatusCode::OK, Json(json!({ "apiKey": updated }))).into_response(),
        )
    }
    .await;
    result.unwrap_or_else(IntoResponse::into_response)
}

async fn api_keys_delete_id_route(
    State(state): State<ProductionState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> Response {
    if let Err(error) = authorize_mutation(&state, &headers) {
        return error.into_response();
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.delete_api_key(&id).await {
        Ok(true) => (StatusCode::OK, Json(json!({ "deleted": true, "id": id }))).into_response(),
        Ok(false) => ApiError::NotFound.into_response(),
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn usage_stats_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
    usage_get_route(State(state), headers).await
}

async fn usage_history_route(State(state): State<ProductionState>, headers: HeaderMap) -> Response {
    if let Err(error) = authenticate_production(&state, &headers) {
        return clear_cookie_on_denied(&state, &headers, error);
    }
    let (db, _) = match state.persistence() {
        Ok(pair) => pair,
        Err(error) => return error.into_response(),
    };
    match db.query_usage_summary().await {
        Ok(summary) => {
            let history: Vec<Value> = summary
                .history
                .into_iter()
                .map(usage_history_json)
                .collect();
            (StatusCode::OK, Json(json!({ "history": history }))).into_response()
        }
        Err(error) => map_db_error(error).into_response(),
    }
}

async fn usage_request_details_route(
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
    match db.list_request_details_sanitized(100).await {
        Ok(records) => {
            let details: Vec<Value> = records
                .into_iter()
                .map(|d| {
                    json!({
                        "id": d.id,
                        "timestamp": d.timestamp,
                        "provider": d.provider,
                        "model": d.model,
                        "connectionId": d.connection_id,
                        "status": d.status,
                        "data": d.data,
                    })
                })
                .collect();
            (StatusCode::OK, Json(json!({ "details": details }))).into_response()
        }
        Err(error) => map_db_error(error).into_response(),
    }
}

#[allow(clippy::too_many_arguments)]
async fn execute_gateway_chat(
    state: &ProductionState,
    db: &Arc<Database>,
    keys: &dyn ExternalKeyProvider,
    api_key: Option<&ApiKeyAccessRecord>,
    client_format: FormatLabel,
    client_headers: &HeaderMap,
    request_body: Value,
    endpoint: &'static str,
) -> Response {
    let Some(body_obj) = request_body.as_object() else {
        return ApiError::InvalidInput.into_response();
    };
    let Some(requested_model) = body_obj
        .get("model")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|m| !m.is_empty())
        .map(str::to_owned)
    else {
        return ApiError::InvalidInput.into_response();
    };

    if let Some(record) = api_key
        && !record.allows_model(&requested_model)
    {
        return ApiError::Forbidden.into_response();
    }

    if translate_request(client_format, client_format, &request_body).is_err() {
        return ApiError::InvalidInput.into_response();
    }

    let candidates = match db
        .resolve_execution_candidates(keys, &requested_model)
        .await
    {
        Ok(list) => list,
        Err(error) => return map_db_error(error).into_response(),
    };
    if candidates.is_empty() {
        return (
            StatusCode::NOT_FOUND,
            Json(json!({"error": "no active provider credentials"})),
        )
            .into_response();
    }

    let client_wants_stream = body_obj
        .get("stream")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let now_secs = state.clock.now();
    let (date_key, timestamp) = format_epoch_utc(now_secs);
    let req_headers_json = headers_to_json(client_headers);
    let mut saw_rate_limit = false;
    let mut last_upstream_rejection: Option<StatusCode> = None;

    for candidate in candidates {
        let upstream_url = provider_endpoint_url(&candidate.base_url, candidate.format);
        let pinned = match state.outbound.validate_target(&upstream_url).await {
            Ok(target) => target,
            Err(error) => return map_outbound_error(error).into_response(),
        };

        let mut prepared_req = request_body.clone();
        if let Some(obj) = prepared_req.as_object_mut() {
            obj.insert(
                "model".to_owned(),
                Value::String(candidate.upstream_model.clone()),
            );
        }
        let Ok(translated_req) = translate_request(client_format, candidate.format, &prepared_req)
        else {
            return ApiError::InvalidInput.into_response();
        };
        let Ok(encoded_body) = serde_json::to_vec(&translated_req) else {
            return ApiError::InvalidInput.into_response();
        };

        let mut upstream_headers = vec![("Content-Type".to_owned(), "application/json".to_owned())];
        if let Some(key) = &candidate.api_key {
            if candidate.format == FormatLabel::Claude {
                upstream_headers.push(("x-api-key".to_owned(), key.clone()));
                upstream_headers.push(("anthropic-version".to_owned(), "2023-06-01".to_owned()));
            } else {
                upstream_headers.push(("Authorization".to_owned(), format!("Bearer {key}")));
            }
        }

        let mut upstream_req =
            OutboundRequest::post(upstream_url, encoded_body).with_headers(upstream_headers);
        if let Some(proxy_cfg) = candidate.proxy.as_ref() {
            let proxy_target = match state.outbound.validate_target(&proxy_cfg.url).await {
                Ok(target) => target,
                Err(error) => return map_outbound_error(error).into_response(),
            };
            let outbound_proxy = match OutboundProxyConfig::with_basic_auth(
                proxy_target,
                proxy_cfg.username.as_deref(),
                proxy_cfg.password.as_deref(),
            ) {
                Ok(cfg) => cfg,
                Err(error) => return map_outbound_error(error).into_response(),
            };
            upstream_req = upstream_req.with_proxy(outbound_proxy);
        }
        let byte_stream = match state
            .outbound
            .execute_pinned_stream(pinned, upstream_req, None)
            .await
        {
            Ok(stream) => stream,
            Err(OutboundError::UnsafeUrl) => return ApiError::InvalidInput.into_response(),
            Err(_) => continue,
        };

        let status = byte_stream.status;
        if status == StatusCode::TOO_MANY_REQUESTS {
            saw_rate_limit = true;
            drop(byte_stream);
            continue;
        }
        if status.is_server_error() {
            drop(byte_stream);
            continue;
        }
        if status.is_client_error() {
            last_upstream_rejection = Some(status);
            let detail_id = next_detail_id("req", now_secs);
            let _ = db
                .record_usage_and_detail(&UsageRecordInput {
                    timestamp: timestamp.clone(),
                    date_key: date_key.clone(),
                    provider: Some(candidate.provider.clone()),
                    model: Some(requested_model.clone()),
                    connection_id: Some(candidate.connection_id),
                    api_key_id: api_key.map(|k| k.id.clone()),
                    endpoint: Some(endpoint.to_owned()),
                    prompt_tokens: 0,
                    completion_tokens: 0,
                    cost: 0.0,
                    detail_id,
                    status: i64::from(status.as_u16()),
                    detail_data: json!({
                        "request": { "headers": req_headers_json },
                        "provider": { "response": { "headers": headers_to_json(&byte_stream.headers), "status": status.as_u16() } }
                    }),
                })
                .await;
            if matches!(
                status,
                StatusCode::UNAUTHORIZED | StatusCode::PAYMENT_REQUIRED | StatusCode::FORBIDDEN
            ) {
                drop(byte_stream);
                continue;
            }
            return (status, Json(json!({"error": "upstream request rejected"}))).into_response();
        }
        if !status.is_success() {
            drop(byte_stream);
            continue;
        }

        let upstream_is_sse = byte_stream
            .headers
            .get(CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/event-stream"));
        let resp_headers_json = headers_to_json(&byte_stream.headers);

        if client_wants_stream {
            return stream_gateway_response(
                Arc::clone(db),
                byte_stream,
                client_format,
                candidate.format,
                candidate.provider,
                candidate.upstream_model,
                candidate.connection_id,
                requested_model,
                api_key.map(|k| k.id.clone()),
                endpoint,
                now_secs,
                timestamp,
                date_key,
                req_headers_json,
                resp_headers_json,
                upstream_is_sse,
            );
        }

        let client_json = if upstream_is_sse {
            let Ok(frames) = collect_sse_frames(byte_stream).await else {
                return ApiError::BadGateway.into_response();
            };
            let Ok(val) = aggregate_sse_to_client_json(candidate.format, client_format, &frames)
            else {
                return ApiError::BadGateway.into_response();
            };
            val
        } else {
            let Ok(raw_body) = collect_stream_bytes(byte_stream, 4 * 1024 * 1024).await else {
                return ApiError::BadGateway.into_response();
            };
            let Ok(upstream_json) = serde_json::from_slice::<Value>(&raw_body) else {
                return ApiError::BadGateway.into_response();
            };
            let Ok(val) = translate_response(candidate.format, client_format, &upstream_json)
            else {
                return ApiError::BadGateway.into_response();
            };
            val
        };

        let (prompt_tokens, completion_tokens) = extract_usage_tokens(client_format, &client_json);
        let cost = db
            .calculate_usage_cost(
                &candidate.provider,
                &candidate.upstream_model,
                prompt_tokens,
                completion_tokens,
            )
            .await
            .unwrap_or(0.0);
        let detail_id = next_detail_id("req", now_secs);
        let _ = db
            .record_usage_and_detail(&UsageRecordInput {
                timestamp,
                date_key,
                provider: Some(candidate.provider),
                model: Some(requested_model),
                connection_id: Some(candidate.connection_id),
                api_key_id: api_key.map(|k| k.id.clone()),
                endpoint: Some(endpoint.to_owned()),
                prompt_tokens,
                completion_tokens,
                cost,
                detail_id,
                status: 200,
                detail_data: json!({
                    "request": { "headers": req_headers_json },
                    "provider": { "response": { "headers": resp_headers_json, "status": 200 } }
                }),
            })
            .await;

        return (StatusCode::OK, Json(client_json)).into_response();
    }

    if saw_rate_limit {
        let mut resp = (
            StatusCode::SERVICE_UNAVAILABLE,
            Json(json!({"error": "all provider accounts rate-limited"})),
        )
            .into_response();
        resp.headers_mut()
            .insert(RETRY_AFTER, HeaderValue::from_static("60"));
        resp
    } else if let Some(status) = last_upstream_rejection {
        upstream_rejection_response(status)
    } else {
        ApiError::BadGateway.into_response()
    }
}

fn upstream_rejection_response(status: StatusCode) -> Response {
    let message = match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            format!(
                "upstream provider rejected credentials ({})",
                status.as_u16()
            )
        }
        StatusCode::PAYMENT_REQUIRED => {
            "upstream provider returned quota/payment error (402)".to_owned()
        }
        _ => "upstream request failed".to_owned(),
    };
    (StatusCode::BAD_GATEWAY, Json(json!({"error": message}))).into_response()
}

#[allow(clippy::too_many_arguments)]
fn stream_gateway_response(
    db: Arc<Database>,
    mut upstream_stream: OutboundByteStream,
    client_format: FormatLabel,
    upstream_format: FormatLabel,
    provider: String,
    upstream_model: String,
    connection_id: String,
    requested_model: String,
    api_key_id: Option<String>,
    endpoint: &'static str,
    now_secs: u64,
    timestamp: String,
    date_key: String,
    req_headers_json: Value,
    resp_headers_json: Value,
    upstream_is_sse: bool,
) -> Response {
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::convert::Infallible>>(32);
    tokio::spawn(async move {
        let mut parser = SseLineParser::new();
        let mut translator_state = StreamTranslatorState::default();
        let mut prompt_tokens = 0i64;
        let mut completion_tokens = 0i64;
        let mut disconnected = false;
        let mut stream_error_status: Option<i64> = None;
        let mut raw_json_buf = Vec::new();

        loop {
            let next = tokio::select! {
                _ = tx.closed() => {
                    disconnected = true;
                    break;
                }
                chunk = upstream_stream.rx.recv() => chunk,
            };
            let Some(item) = next else {
                break;
            };
            let chunk = match item {
                Ok(c) => c,
                Err(OutboundError::Timeout) => {
                    stream_error_status = Some(504);
                    break;
                }
                Err(_) => {
                    stream_error_status = Some(502);
                    break;
                }
            };
            if !upstream_is_sse {
                raw_json_buf.extend_from_slice(&chunk);
                if raw_json_buf.len() > 2 * 1024 * 1024 {
                    stream_error_status = Some(502);
                    break;
                }
                continue;
            }
            let Ok(frames) = parser.feed(&chunk) else {
                stream_error_status = Some(502);
                break;
            };
            if !emit_translated_sse_frames(
                &tx,
                frames,
                upstream_format,
                client_format,
                &mut translator_state,
                &mut prompt_tokens,
                &mut completion_tokens,
            )
            .await
            {
                disconnected = true;
                break;
            }
        }

        if !disconnected && stream_error_status.is_none() {
            if upstream_is_sse {
                match parser.finish() {
                    Ok(tail_frames) => {
                        if !tail_frames.is_empty()
                            && !emit_translated_sse_frames(
                                &tx,
                                tail_frames,
                                upstream_format,
                                client_format,
                                &mut translator_state,
                                &mut prompt_tokens,
                                &mut completion_tokens,
                            )
                            .await
                        {
                            disconnected = true;
                        }
                    }
                    Err(_) => {
                        stream_error_status = Some(502);
                    }
                }
            } else if let Ok(up_json) = serde_json::from_slice::<Value>(&raw_json_buf)
                && let Ok(client_json) =
                    translate_response(upstream_format, client_format, &up_json)
            {
                let (p, c) = extract_usage_tokens(client_format, &client_json);
                prompt_tokens = p;
                completion_tokens = c;
                for frame in render_json_as_sse_frames(client_format, &client_json) {
                    if tx
                        .send(Ok(Bytes::from(frame.to_sse_bytes())))
                        .await
                        .is_err()
                    {
                        disconnected = true;
                        break;
                    }
                }
            } else {
                stream_error_status = Some(502);
            }
        }

        drop(upstream_stream);
        let final_status = if disconnected {
            499
        } else {
            stream_error_status.unwrap_or(200)
        };
        let cost = db
            .calculate_usage_cost(&provider, &upstream_model, prompt_tokens, completion_tokens)
            .await
            .unwrap_or(0.0);
        let detail_id = next_detail_id("stream", now_secs);
        let _ = db
            .record_usage_and_detail(&UsageRecordInput {
                timestamp,
                date_key,
                provider: Some(provider),
                model: Some(requested_model),
                connection_id: Some(connection_id),
                api_key_id,
                endpoint: Some(endpoint.to_owned()),
                prompt_tokens,
                completion_tokens,
                cost,
                detail_id,
                status: final_status,
                detail_data: json!({
                    "request": { "headers": req_headers_json },
                    "provider": { "response": { "headers": resp_headers_json, "disconnected": disconnected } }
                }),
            })
            .await;
    });

    let mut resp = Response::new(Body::from_stream(ReceiverStream::new(rx)));
    *resp.status_mut() = StatusCode::OK;
    resp.headers_mut().insert(
        CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream; charset=utf-8"),
    );
    resp.headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp.headers_mut()
        .insert(CONNECTION, HeaderValue::from_static("keep-alive"));
    resp
}

async fn emit_translated_sse_frames(
    tx: &tokio::sync::mpsc::Sender<Result<Bytes, std::convert::Infallible>>,
    frames: Vec<crate::stream::SseFrame>,
    upstream_format: FormatLabel,
    client_format: FormatLabel,
    translator_state: &mut StreamTranslatorState,
    prompt_tokens: &mut i64,
    completion_tokens: &mut i64,
) -> bool {
    for frame in frames {
        for out_frame in
            translate_sse_event(upstream_format, client_format, &frame, translator_state)
        {
            if !out_frame.is_done()
                && let Ok(val) = serde_json::from_str::<Value>(&out_frame.data)
            {
                let (p, c) = extract_usage_tokens(client_format, &val);
                if p > 0 {
                    *prompt_tokens = p;
                }
                if c > 0 {
                    *completion_tokens = c;
                }
            }
            if tx
                .send(Ok(Bytes::from(out_frame.to_sse_bytes())))
                .await
                .is_err()
            {
                return false;
            }
        }
    }
    true
}

async fn collect_stream_bytes(
    mut stream: OutboundByteStream,
    max_bytes: usize,
) -> Result<Vec<u8>, OutboundError> {
    let mut out = Vec::new();
    while let Some(item) = stream.rx.recv().await {
        let chunk = item?;
        if out.len().saturating_add(chunk.len()) > max_bytes {
            return Err(OutboundError::ResponseTooLarge);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

fn provider_endpoint_url(base_url: &str, format: FormatLabel) -> String {
    let trimmed = base_url.trim_end_matches('/');
    match format {
        FormatLabel::OpenAi => {
            if trimmed.ends_with("/chat/completions") {
                trimmed.to_owned()
            } else {
                format!("{trimmed}/chat/completions")
            }
        }
        FormatLabel::Claude => {
            if trimmed.ends_with("/messages") {
                trimmed.to_owned()
            } else {
                format!("{trimmed}/messages")
            }
        }
        FormatLabel::OpenAiResponses => {
            if trimmed.ends_with("/responses") {
                trimmed.to_owned()
            } else {
                format!("{trimmed}/responses")
            }
        }
    }
}

fn headers_to_json(headers: &HeaderMap) -> Value {
    let mut map = Map::new();
    for (name, value) in headers {
        if let Ok(text) = value.to_str() {
            map.insert(name.as_str().to_owned(), Value::String(text.to_owned()));
        }
    }
    Value::Object(map)
}

fn format_epoch_utc(secs: u64) -> (String, String) {
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(m <= 2);

    let date = format!("{year:04}-{m:02}-{d:02}");
    let iso = format!("{date}T{hour:02}:{minute:02}:{second:02}Z");
    (date, iso)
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

    #[tokio::test]
    async fn provider_nodes_and_validation_enforce_auth_csrf_save_ssrf_and_wire_use_ssrf() {
        use crate::db::ProviderConnectionInput;
        use crate::outbound::{OutboundClientConfig, StaticDnsResolver};
        use std::net::Ipv4Addr;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };

        let root = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-api-ssrf-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let db = Arc::new(Database::open(&root).await.unwrap());
        db.migrate().await.unwrap();
        let keys: Arc<dyn ExternalKeyProvider> =
            Arc::new(crate::keys::InMemoryKeyProvider::single(1, [44u8; 32]).unwrap());
        let config = auth_config(CookieTransport::LoopbackHttp);
        let clock = Arc::new(ManualClock::new(2_000));

        // Local mock wire upstream + local redirect-to-metadata trap.
        let trap_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let trap_port = trap_listener.local_addr().unwrap().port();
        let trap_handle = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = trap_listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let _ = sock.read(&mut buf).await;
                let _ = sock
                    .write_all(b"HTTP/1.1 302 Found\r\nLocation: http://169.254.169.254/latest/meta-data/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
                let _ = sock.shutdown().await;
            }
        });

        let ok_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let ok_port = ok_listener.local_addr().unwrap().port();
        let captured_auth = Arc::new(Mutex::new(Vec::<String>::new()));
        let captured_auth_clone = Arc::clone(&captured_auth);
        let ok_handle = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = ok_listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let n = sock.read(&mut buf).await.unwrap_or(0);
                captured_auth_clone
                    .lock()
                    .unwrap()
                    .push(String::from_utf8_lossy(&buf[..n]).to_string());
                let _ = sock
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                    )
                    .await;
                let _ = sock.shutdown().await;
            }
        });

        let resolver = Arc::new(StaticDnsResolver::new(vec![
            (
                "public.example".to_owned(),
                vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
            ),
            (
                "wire-ok.example".to_owned(),
                vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            ),
            (
                "wire-trap.example".to_owned(),
                vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            ),
            (
                "mixed.example".to_owned(),
                vec![
                    IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34)),
                    IpAddr::V4(Ipv4Addr::new(10, 0, 0, 1)),
                ],
            ),
        ]));
        let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
            resolver,
            OutboundClientConfig::default(),
            vec![ok_port, trap_port],
        ));
        let router = production_router_with_outbound(
            Some(config),
            Some(db.clone()),
            Some(keys.clone()),
            outbound,
            clock,
        )
        .layer(axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:4100".parse::<SocketAddr>().unwrap(),
        ));

        // 1. Auth precedence: unauthenticated invalid JSON must fail 401 before parsing.
        for (method, path) in [
            (Method::GET, "/api/provider-nodes"),
            (Method::POST, "/api/provider-nodes"),
            (Method::POST, "/api/provider-nodes/validate"),
            (Method::POST, "/api/providers/validate"),
        ] {
            let unauth = router
                .clone()
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .body(Body::from("not json"))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
        }

        let login_res = login(&router, PASSWORD).await;
        let cookie = cookie_from(&login_res);
        let csrf = csrf_for(&router, &cookie).await;

        // 2. CSRF / Origin precedence on mutation routes.
        let missing_csrf = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/provider-nodes")
                    .header("cookie", &cookie)
                    .header("origin", ORIGIN_VALUE)
                    .header("sec-fetch-site", "same-origin")
                    .header("content-type", "application/json")
                    .body(Body::from("{"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_csrf.status(), StatusCode::UNAUTHORIZED);

        // 3. Save-boundary SSRF rejections leave DB empty.
        for bad_url in [
            "http://127.0.0.1/v1",
            "http://localhost/v1",
            "http://localhost./v1",
            "http://169.254.169.254/latest/meta-data/",
            "http://[::1]/v1",
            "http://2130706433/v1",
            "https://user:pass@public.example/v1",
            "https://mixed.example/v1",
            "https://unlisted.example/v1",
        ] {
            let res = router
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/api/provider-nodes")
                        .header("cookie", &cookie)
                        .header("x-csrf-token", &csrf)
                        .header("origin", ORIGIN_VALUE)
                        .header("sec-fetch-site", "same-origin")
                        .header("content-type", "application/json")
                        .body(Body::from(
                            serde_json::to_vec(&json!({
                                "id": "bad-node",
                                "type": "openai-compatible",
                                "name": "Bad",
                                "baseUrl": bad_url
                            }))
                            .unwrap(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                res.status(),
                StatusCode::BAD_REQUEST,
                "save accepted unsafe URL {bad_url}"
            );
        }
        assert!(db.list_provider_nodes().await.unwrap().is_empty());

        // 4. Positive save via POST /api/provider-nodes + listing via GET /api/provider-nodes.
        let save_ok = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/provider-nodes")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("origin", ORIGIN_VALUE)
                    .header("sec-fetch-site", "same-origin")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "id": "wire-node",
                            "type": "openai-compatible",
                            "name": "Wire Node",
                            "baseUrl": format!("http://wire-ok.example:{ok_port}/v1/models")
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(save_ok.status(), StatusCode::CREATED);

        let list_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::GET)
                    .uri("/api/provider-nodes")
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(list_res.status(), StatusCode::OK);
        let list_json = response_json(list_res).await;
        assert_eq!(list_json["nodes"].as_array().unwrap().len(), 1);
        assert_eq!(list_json["nodes"][0]["id"], "wire-node");

        // 5. Saved-node-ID validation and direct-URL validation execute pinned HTTP probes.
        let val_by_id = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/provider-nodes/validate")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("origin", ORIGIN_VALUE)
                    .header("sec-fetch-site", "same-origin")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"nodeId":"wire-node"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(val_by_id.status(), StatusCode::OK);
        let val_by_id_json = response_json(val_by_id).await;
        assert_eq!(val_by_id_json["valid"], true);
        assert_eq!(val_by_id_json["status"], 200);

        // Connection-ID validation sends encrypted apiKey over pinned transport cleanly.
        db.upsert_provider_connection(
            keys.as_ref(),
            &ProviderConnectionInput {
                id: "conn-ok".to_owned(),
                provider: "openai-compatible".to_owned(),
                auth_type: "apikey".to_owned(),
                name: "Conn OK".to_owned(),
                email: None,
                priority: 1,
                is_active: true,
                data: json!({
                    "baseUrl": format!("http://wire-ok.example:{ok_port}/v1/chat"),
                    "apiKey": "provider-secret-key"
                }),
                created_at: "2026-12-09T00:00:00Z".to_owned(),
                updated_at: "2026-12-09T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let val_conn = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/providers/validate")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("origin", ORIGIN_VALUE)
                    .header("sec-fetch-site", "same-origin")
                    .header("content-type", "application/json")
                    .body(Body::from(r#"{"connectionId":"conn-ok"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(val_conn.status(), StatusCode::OK);
        assert!(captured_auth.lock().unwrap().iter().any(|raw| {
            raw.to_ascii_lowercase()
                .contains("authorization: bearer provider-secret-key")
        }));

        // 6. Upstream 302 redirect to metadata IP fails closed with 400.
        let trap_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/providers/validate")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("origin", ORIGIN_VALUE)
                    .header("sec-fetch-site", "same-origin")
                    .header("content-type", "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "baseUrl": format!("http://wire-trap.example:{trap_port}/check")
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(trap_res.status(), StatusCode::BAD_REQUEST);

        // 7. Legacy pre-existing DB node row containing forbidden URL fails closed at use time.
        db.insert_raw_provider_node_for_test(
            "legacy-evil-node",
            "openai-compatible",
            "Legacy Evil",
            &json!({ "baseUrl": "http://169.254.169.254/latest/meta-data/" }),
        )
        .await
        .unwrap();
        for endpoint in ["/api/provider-nodes/validate", "/api/providers/validate"] {
            let legacy_res = router
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri(endpoint)
                        .header("cookie", &cookie)
                        .header("x-csrf-token", &csrf)
                        .header("origin", ORIGIN_VALUE)
                        .header("sec-fetch-site", "same-origin")
                        .header("content-type", "application/json")
                        .body(Body::from(r#"{"nodeId":"legacy-evil-node"}"#))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                legacy_res.status(),
                StatusCode::BAD_REQUEST,
                "legacy node unexpectedly allowed at {endpoint}"
            );
        }

        // 8. Conflicting nodeId + baseUrl OR baseUrl + url rejects 400 cleanly.
        for conflicting in [
            r#"{"nodeId":"wire-node","baseUrl":"https://public.example/v1"}"#,
            r#"{"baseUrl":"https://public.example/v1","url":"http://127.0.0.1/admin"}"#,
        ] {
            let conflict = router
                .clone()
                .oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/api/providers/validate")
                        .header("cookie", &cookie)
                        .header("x-csrf-token", &csrf)
                        .header("origin", ORIGIN_VALUE)
                        .header("sec-fetch-site", "same-origin")
                        .header("content-type", "application/json")
                        .body(Body::from(conflicting))
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(conflict.status(), StatusCode::BAD_REQUEST);
        }

        trap_handle.abort();
        ok_handle.abort();
        db.close().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn upstream_401_402_triggers_fallback_and_never_emits_local_401() {
        use crate::db::{ApiKeyInput, ComboInput, ProviderConnectionInput};
        use crate::outbound::{OutboundClientConfig, StaticDnsResolver};
        use std::net::Ipv4Addr;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };

        let root = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-api-p4-exec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let db = Arc::new(Database::open(&root).await.unwrap());
        db.migrate().await.unwrap();
        let keys: Arc<dyn ExternalKeyProvider> =
            Arc::new(crate::keys::InMemoryKeyProvider::single(1, [88u8; 32]).unwrap());
        let config = auth_config(CookieTransport::LoopbackHttp);
        let clock = Arc::new(ManualClock::new(1_765_324_800));

        // 1. Primary auth/quota/error server; combo requests fall back to Claude on 401/402/403/5xx,
        // while direct requests expose deterministic exhausted mappings and exact 4xx/429 preservation.
        let (rl_port, rl_hits, rl_handle) = spawn_http_script_server(vec![
            "HTTP/1.1 401 Unauthorized\r\nSet-Cookie: upstream-401=rl-secret-cookie\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned(),
            "HTTP/1.1 402 Payment Required\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned(),
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
            "HTTP/1.1 500 Internal Server Error\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned(),
            "HTTP/1.1 401 Unauthorized\r\nSet-Cookie: upstream-401=rl-secret-cookie\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned(),
            "HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
            "HTTP/1.1 402 Payment Required\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned(),
            "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned(),
            "HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
            "HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned(),
            "HTTP/1.1 422 Unprocessable Entity\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                .to_owned(),
        ])
        .await;

        // 2. Fallback Claude server supporting JSON -> OpenAI, SSE -> OpenAI SSE, and forced SSE -> JSON.
        let claude_json_body = json!({
            "id": "msg_claude_1",
            "type": "message",
            "role": "assistant",
            "model": "claude-sonnet",
            "stop_reason": "end_turn",
            "content": [{ "type": "text", "text": "Hello from Claude fallback!" }],
            "usage": { "input_tokens": 14, "output_tokens": 6 }
        })
        .to_string();
        let claude_sse_body = concat!(
            "event: message_start\n",
            "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_s9\",\"model\":\"claude-sonnet\",\"usage\":{\"input_tokens\":8,\"output_tokens\":0}}}\n\n",
            "event: content_block_delta\n",
            "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"streamed\"}}\n\n",
            "event: message_delta\n",
            "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":4}}\n\n",
            "event: message_stop\n",
            "data: {\"type\":\"message_stop\"}\n\n"
        );
        let claude_json_response = format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nSet-Cookie: upstream=secret-cookie\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
            claude_json_body.len(),
            claude_json_body
        );
        let (cl_port, cl_captured, cl_handle) = spawn_http_script_server(vec![
            claude_json_response.clone(),
            claude_json_response.clone(),
            claude_json_response.clone(),
            claude_json_response,
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                claude_sse_body.len(),
                claude_sse_body
            ),
            format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                claude_sse_body.len(),
                claude_sse_body
            ),
        ])
        .await;

        async fn spawn_http_script_server(
            responses: Vec<String>,
        ) -> (u16, Arc<Mutex<Vec<String>>>, tokio::task::JoinHandle<()>) {
            let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let captured = Arc::new(Mutex::new(Vec::new()));
            let captured_clone = Arc::clone(&captured);
            let handle = tokio::spawn(async move {
                for response in responses {
                    let Ok((mut socket, _)) = listener.accept().await else {
                        break;
                    };
                    let mut buf = [0u8; 4096];
                    let n = socket.read(&mut buf).await.unwrap_or(0);
                    captured_clone
                        .lock()
                        .unwrap()
                        .push(String::from_utf8_lossy(&buf[..n]).to_string());
                    let _ = socket.write_all(response.as_bytes()).await;
                    let _ = socket.shutdown().await;
                }
            });
            (port, captured, handle)
        }

        let resolver = Arc::new(StaticDnsResolver::new(vec![
            (
                "rl.example".to_owned(),
                vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            ),
            (
                "cl.example".to_owned(),
                vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            ),
        ]));
        let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
            resolver,
            OutboundClientConfig::default(),
            vec![rl_port, cl_port],
        ));
        let router = production_router_with_outbound(
            Some(config),
            Some(db.clone()),
            Some(keys.clone()),
            outbound,
            clock,
        )
        .layer(axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:4300".parse::<SocketAddr>().unwrap(),
        ));

        db.upsert_api_key(
            keys.as_ref(),
            &ApiKeyInput {
                id: "k-pub".to_owned(),
                plaintext_key: "sk-live-wire".to_owned(),
                name: "Wire Key".to_owned(),
                machine_id: None,
                is_active: true,
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                access_restricted: false,
                access_allow: None,
            },
        )
        .await
        .unwrap();

        db.upsert_combo(&ComboInput {
            id: "combo-main".to_owned(),
            name: "smart".to_owned(),
            kind: "fallback".to_owned(),
            models: json!(["openai/gpt-primary", "claude/claude-sonnet"]),
            created_at: "2026-12-10T00:00:00Z".to_owned(),
            updated_at: "2026-12-10T00:00:00Z".to_owned(),
        })
        .await
        .unwrap();

        db.upsert_provider_connection(
            keys.as_ref(),
            &ProviderConnectionInput {
                id: "conn-rl".to_owned(),
                provider: "openai".to_owned(),
                auth_type: "apikey".to_owned(),
                name: "RL".to_owned(),
                email: None,
                priority: 20,
                is_active: true,
                data: json!({ "baseUrl": format!("http://rl.example:{rl_port}/v1"), "apiKey": "rl-secret" }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        db.upsert_provider_connection(
            keys.as_ref(),
            &ProviderConnectionInput {
                id: "conn-cl".to_owned(),
                provider: "claude".to_owned(),
                auth_type: "apikey".to_owned(),
                name: "CL".to_owned(),
                email: None,
                priority: 10,
                is_active: true,
                data: json!({ "baseUrl": format!("http://cl.example:{cl_port}/v1"), "apiKey": "cl-secret" }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        let send_chat = |model: &str, message: &str| {
            let r = router.clone();
            let model = model.to_owned();
            let message = message.to_owned();
            async move {
                r.oneshot(
                    Request::builder()
                        .method(Method::POST)
                        .uri("/v1/chat/completions")
                        .header(AUTHORIZATION, "Bearer sk-live-wire")
                        .header(CONTENT_TYPE, "application/json")
                        .body(Body::from(
                            serde_json::to_vec(&json!({
                                "model": model,
                                "messages": [{ "role": "user", "content": message }]
                            }))
                            .unwrap(),
                        ))
                        .unwrap(),
                )
                .await
                .unwrap()
            }
        };

        // A. OpenAI JSON combo requests fall back from upstream 401, 402, 403, and 500 to Claude.
        for (idx, prompt) in [
            "Hi Claude after 401",
            "Hi Claude after 402",
            "Hi Claude after 403",
            "Hi Claude after 500",
        ]
        .iter()
        .enumerate()
        {
            let chat_res = send_chat("smart", prompt).await;
            assert_eq!(chat_res.status(), StatusCode::OK);
            let chat_json = response_json(chat_res).await;
            assert_eq!(
                chat_json["choices"][0]["message"]["content"],
                "Hello from Claude fallback!"
            );
            assert_eq!(chat_json["usage"]["prompt_tokens"], 14);
            assert_eq!(chat_json["usage"]["completion_tokens"], 6);
            assert_eq!(rl_hits.lock().unwrap().len(), idx + 1);
            assert!(
                cl_captured.lock().unwrap()[idx]
                    .to_ascii_lowercase()
                    .contains("x-api-key: cl-secret")
            );
        }

        // B. Streaming SSE OpenAI -> Claude -> OpenAI SSE chunks + [DONE].
        let sse_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v1/chat/completions")
                    .header(AUTHORIZATION, "Bearer sk-live-wire")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "model": "claude/claude-sonnet",
                            "stream": true,
                            "messages": [{ "role": "user", "content": "Stream please" }]
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(sse_res.status(), StatusCode::OK);
        let sse_bytes = to_bytes(sse_res.into_body(), 1024 * 128).await.unwrap();
        let sse_text = String::from_utf8(sse_bytes.to_vec()).unwrap();
        assert!(sse_text.contains("streamed"));
        assert!(sse_text.contains("[DONE]"));

        // C. Forced SSE from upstream aggregated to JSON when client requests JSON (`Accept: application/json`).
        let forced_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v1/chat/completions")
                    .header(AUTHORIZATION, "Bearer sk-live-wire")
                    .header(axum::http::header::ACCEPT, "application/json")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "model": "claude/claude-sonnet",
                            "messages": [{ "role": "user", "content": "JSON only" }]
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(forced_res.status(), StatusCode::OK);
        let forced_json = response_json(forced_res).await;
        assert_eq!(forced_json["choices"][0]["message"]["content"], "streamed");

        // D. Exhausted upstream 401/403/402 map to 502 with explicit messages, while 429/5xx/400/404/422 preserve semantics.
        let exhausted_401 = send_chat("openai/gpt-primary", "exhaust 401").await;
        assert_eq!(exhausted_401.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(
            response_json(exhausted_401).await["error"],
            "upstream provider rejected credentials (401)"
        );

        let exhausted_403 = send_chat("openai/gpt-primary", "exhaust 403").await;
        assert_eq!(exhausted_403.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(
            response_json(exhausted_403).await["error"],
            "upstream provider rejected credentials (403)"
        );

        let exhausted_402 = send_chat("openai/gpt-primary", "exhaust 402").await;
        assert_eq!(exhausted_402.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(
            response_json(exhausted_402).await["error"],
            "upstream provider returned quota/payment error (402)"
        );

        let exhausted_429 = send_chat("openai/gpt-primary", "exhaust 429").await;
        assert_eq!(exhausted_429.status(), StatusCode::SERVICE_UNAVAILABLE);
        assert_eq!(
            exhausted_429
                .headers()
                .get(RETRY_AFTER)
                .unwrap()
                .to_str()
                .unwrap(),
            "60"
        );
        assert_eq!(
            response_json(exhausted_429).await["error"],
            "all provider accounts rate-limited"
        );

        let exhausted_502 = send_chat("openai/gpt-primary", "exhaust 502").await;
        assert_eq!(exhausted_502.status(), StatusCode::BAD_GATEWAY);
        assert_eq!(
            response_json(exhausted_502).await["error"],
            "upstream request failed"
        );

        let cl_hits_before_4xx = cl_captured.lock().unwrap().len();
        for expected_status in [
            StatusCode::BAD_REQUEST,
            StatusCode::NOT_FOUND,
            StatusCode::UNPROCESSABLE_ENTITY,
        ] {
            let preserved = send_chat("smart", "non-fallback 4xx").await;
            assert_eq!(preserved.status(), expected_status);
            assert_eq!(
                response_json(preserved).await["error"],
                "upstream request rejected"
            );
        }
        assert_eq!(cl_captured.lock().unwrap().len(), cl_hits_before_4xx);
        assert_eq!(rl_hits.lock().unwrap().len(), 12);

        // E. Usage API & scrubbed requestDetails verification.
        let login_res = login(&router, PASSWORD).await;
        let cookie = cookie_from(&login_res);
        let usage_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/usage")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(usage_res.status(), StatusCode::OK);
        let usage_json = response_json(usage_res).await;
        assert_eq!(usage_json["totalRequests"].as_i64(), Some(15));
        // Ensures 4 fallback JSON replies (4 * 14) + streamed Claude (8) + forced SSE (8) are all accounted.
        assert_eq!(usage_json["totalPromptTokens"].as_i64(), Some(72));
        assert_eq!(usage_json["totalCompletionTokens"].as_i64(), Some(32));

        // Exported DB details preserve all 15 rows (6 success + 9 client errors) with per-status scrubbed payloads.
        let exported = db.export_database(keys.as_ref()).await.unwrap();
        let details = exported["requestDetails"].as_array().unwrap();
        assert_eq!(details.len(), 15);
        for (expected_status, expected_count) in [
            (200_i64, 6_usize),
            (401, 2),
            (402, 2),
            (403, 2),
            (400, 1),
            (404, 1),
            (422, 1),
        ] {
            let matching: Vec<_> = details
                .iter()
                .filter(|d| d["status"].as_i64() == Some(expected_status))
                .collect();
            assert_eq!(
                matching.len(),
                expected_count,
                "unexpected requestDetails count for status {expected_status}"
            );
            if matches!(expected_status, 401 | 402 | 403) {
                for row in matching {
                    assert_eq!(
                        row["data"]["provider"]["response"]["status"].as_i64(),
                        Some(expected_status)
                    );
                    assert_eq!(
                        row["data"]["request"]["headers"]["authorization"].as_str(),
                        Some("[REDACTED]")
                    );
                    if expected_status == 401 {
                        assert_eq!(
                            row["data"]["provider"]["response"]["headers"]["set-cookie"].as_str(),
                            Some("[REDACTED]")
                        );
                    }
                }
            }
        }
        let details_str = serde_json::to_string(details).unwrap();
        assert!(!details_str.contains("sk-live-wire"));
        assert!(!details_str.contains("secret-cookie"));
        assert!(!details_str.contains("rl-secret-cookie"));
        assert!(!details_str.contains("cl-secret"));
        assert!(!details_str.contains("rl-secret"));

        // F. Legacy unsafe connection URL inserted raw fails closed 400 (SSRF).
        db.insert_raw_provider_connection_for_test(
            keys.as_ref(),
            &ProviderConnectionInput {
                id: "conn-evil-raw".to_owned(),
                provider: "openai-responses".to_owned(),
                auth_type: "apikey".to_owned(),
                name: "Evil Raw".to_owned(),
                email: None,
                priority: 99,
                is_active: true,
                data: json!({ "baseUrl": "http://169.254.169.254/v1", "apiKey": "k" }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        let ssrf_err = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v1/responses")
                    .header(AUTHORIZATION, "Bearer sk-live-wire")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "model": "openai-responses/gpt-4.1",
                            "input": "blocked"
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ssrf_err.status(), StatusCode::BAD_REQUEST);

        rl_handle.abort();
        cl_handle.abort();
        db.close().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn stream_gateway_handles_trailing_eof_frame_disconnect_499_and_non_sse_claude_stream() {
        use crate::db::{ApiKeyInput, ProviderConnectionInput};
        use crate::outbound::{OutboundClientConfig, StaticDnsResolver};
        use http_body_util::BodyExt as _;
        use std::net::Ipv4Addr;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };

        let root = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-api-p4-edge-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let db = Arc::new(Database::open(&root).await.unwrap());
        db.migrate().await.unwrap();
        let keys: Arc<dyn ExternalKeyProvider> =
            Arc::new(crate::keys::InMemoryKeyProvider::single(1, [89u8; 32]).unwrap());
        let config = auth_config(CookieTransport::LoopbackHttp);
        let clock = Arc::new(ManualClock::new(1_765_325_000));

        // Server 1: non-SSE JSON OpenAI upstream + trailing SSE without blank line.
        let json_body = json!({
            "id": "chatcmpl-non-sse",
            "object": "chat.completion",
            "model": "gpt-4o",
            "choices": [{ "index": 0, "message": { "role": "assistant", "content": "plain-reply" }, "finish_reason": "stop" }],
            "usage": { "prompt_tokens": 5, "completion_tokens": 3, "total_tokens": 8 }
        })
        .to_string();
        let tail_sse = "data: {\"id\":\"tail\",\"choices\":[{\"index\":0,\"delta\":{\"content\":\"tail-ok\"},\"finish_reason\":\"stop\"}]}\n\ndata: [DONE]";
        let listener1 = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port1 = listener1.local_addr().unwrap().port();
        let h1 = tokio::spawn(async move {
            let responses = [
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    json_body.len(),
                    json_body
                ),
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    tail_sse.len(),
                    tail_sse
                ),
            ];
            for resp in responses {
                let Ok((mut sock, _)) = listener1.accept().await else {
                    break;
                };
                let mut buf = [0u8; 2048];
                let _ = sock.read(&mut buf).await;
                let _ = sock.write_all(resp.as_bytes()).await;
                let _ = sock.shutdown().await;
            }
        });

        // Server 2: hangs mid-stream until downstream client drops connection.
        let listener2 = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port2 = listener2.local_addr().unwrap().port();
        let (closed_tx, closed_rx) = tokio::sync::oneshot::channel::<()>();
        let h2 = tokio::spawn(async move {
            let Ok((mut sock, _)) = listener2.accept().await else {
                return;
            };
            let mut buf = [0u8; 2048];
            let _ = sock.read(&mut buf).await;
            let _ = sock
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\n\r\nevent: content_block_delta\ndata: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"first\"}}\n\n")
                .await;
            let mut drain = [0u8; 64];
            while let Ok(n) = sock.read(&mut drain).await {
                if n == 0 {
                    break;
                }
            }
            let _ = closed_tx.send(());
        });

        let resolver = Arc::new(StaticDnsResolver::new(vec![
            (
                "edge1.example".to_owned(),
                vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            ),
            (
                "edge2.example".to_owned(),
                vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            ),
        ]));
        let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
            resolver,
            OutboundClientConfig::default(),
            vec![port1, port2],
        ));
        let router = production_router_with_outbound(
            Some(config),
            Some(db.clone()),
            Some(keys.clone()),
            outbound,
            clock,
        )
        .layer(axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:4310".parse::<SocketAddr>().unwrap(),
        ));

        db.upsert_api_key(
            keys.as_ref(),
            &ApiKeyInput {
                id: "k-edge".to_owned(),
                plaintext_key: "sk-edge".to_owned(),
                name: "Edge Key".to_owned(),
                machine_id: None,
                is_active: true,
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                access_restricted: false,
                access_allow: None,
            },
        )
        .await
        .unwrap();

        db.upsert_provider_connection(
            keys.as_ref(),
            &ProviderConnectionInput {
                id: "conn-edge1".to_owned(),
                provider: "openai".to_owned(),
                auth_type: "apikey".to_owned(),
                name: "Edge 1".to_owned(),
                email: None,
                priority: 10,
                is_active: true,
                data: json!({ "baseUrl": format!("http://edge1.example:{port1}/v1"), "apiKey": "edge1-key" }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();
        db.upsert_provider_connection(
            keys.as_ref(),
            &ProviderConnectionInput {
                id: "conn-edge2".to_owned(),
                provider: "claude".to_owned(),
                auth_type: "apikey".to_owned(),
                name: "Edge 2".to_owned(),
                email: None,
                priority: 10,
                is_active: true,
                data: json!({ "baseUrl": format!("http://edge2.example:{port2}/v1"), "apiKey": "edge2-key" }),
                created_at: "2026-12-10T00:00:00Z".to_owned(),
                updated_at: "2026-12-10T00:00:00Z".to_owned(),
            },
        )
        .await
        .unwrap();

        // 1. /v1/messages (Claude) with stream=true against non-SSE JSON OpenAI upstream emits Claude SSE events.
        let claude_stream_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v1/messages")
                    .header("x-api-key", "sk-edge")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "model": "openai/gpt-4o",
                            "stream": true,
                            "messages": [{ "role": "user", "content": "hi" }]
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(claude_stream_res.status(), StatusCode::OK);
        let cl_text = String::from_utf8(
            to_bytes(claude_stream_res.into_body(), 1024 * 64)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(cl_text.contains("event: message_start"));
        assert!(cl_text.contains("plain-reply"));
        assert!(cl_text.contains("event: message_stop"));

        // 2. Trailing SSE frame without final blank line (`[DONE]`) is flushed via parser.finish().
        let tail_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v1/chat/completions")
                    .header(AUTHORIZATION, "Bearer sk-edge")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "model": "openai/gpt-4o",
                            "stream": true,
                            "messages": [{ "role": "user", "content": "tail" }]
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(tail_res.status(), StatusCode::OK);
        let tail_text = String::from_utf8(
            to_bytes(tail_res.into_body(), 1024 * 64)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(tail_text.contains("tail-ok"));
        assert!(tail_text.contains("[DONE]"));

        // 3. Downstream client drop mid-stream closes upstream socket cleanly and records 499 in requestDetails.
        let hang_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v1/chat/completions")
                    .header(AUTHORIZATION, "Bearer sk-edge")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        serde_json::to_vec(&json!({
                            "model": "claude/claude-sonnet",
                            "stream": true,
                            "messages": [{ "role": "user", "content": "hang" }]
                        }))
                        .unwrap(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(hang_res.status(), StatusCode::OK);
        let mut hang_body = hang_res.into_body();
        let first_frame = hang_body.frame().await.unwrap().unwrap();
        assert!(!first_frame.data_ref().unwrap().is_empty());
        drop(hang_body);
        tokio::time::timeout(std::time::Duration::from_millis(500), closed_rx)
            .await
            .expect("client drop should abort upstream socket")
            .unwrap();
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let exported = db.export_database(keys.as_ref()).await.unwrap();
        assert!(
            exported["requestDetails"]
                .as_array()
                .unwrap()
                .iter()
                .any(|d| d["status"] == 499)
        );

        h1.abort();
        h2.abort();
        db.close().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn compatibility_core_endpoints_enforce_t010_count_tokens_web_fetch_ssrf_and_crud_auth() {
        use crate::outbound::{OutboundClientConfig, StaticDnsResolver};
        use std::net::Ipv4Addr;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };

        let root = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-api-p5-compat-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let db = Arc::new(Database::open(&root).await.unwrap());
        db.migrate().await.unwrap();
        let keys: Arc<dyn ExternalKeyProvider> =
            Arc::new(crate::keys::InMemoryKeyProvider::single(1, [71u8; 32]).unwrap());
        let config = auth_config(CookieTransport::LoopbackHttp);
        let clock = Arc::new(ManualClock::new(1_765_330_000));

        // Local web fixture listener + local OpenAI Responses upstream for compact.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let req_text = String::from_utf8_lossy(&buf[..n]);
                    let (ctype, body) = if req_text.starts_with("GET ") {
                        ("text/plain", "fetched-public-doc".to_owned())
                    } else {
                        (
                            "application/json",
                            json!({
                                "id": "resp-compact-1",
                                "object": "response",
                                "status": "completed",
                                "model": "gpt-4o",
                                "output": [{ "type": "message", "role": "assistant", "content": [{ "type": "output_text", "text": "compacted" }] }],
                                "usage": { "input_tokens": 4, "output_tokens": 2 }
                            })
                            .to_string(),
                        )
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });

        let dns = Arc::new(StaticDnsResolver::new(vec![(
            "public.example.test".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        )]));
        let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
            dns,
            OutboundClientConfig::default(),
            vec![port],
        ));
        let router = production_router_with_outbound(
            Some(config),
            Some(db.clone()),
            Some(keys.clone()),
            outbound,
            clock,
        )
        .layer(axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:4311".parse::<SocketAddr>().unwrap(),
        ));

        // Health & require-login endpoints work safely without exposing secrets.
        let health = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/health")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(health.status(), StatusCode::NO_CONTENT);

        let req_login = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/settings/require-login")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(req_login.status(), StatusCode::OK);
        let req_login_json: Value =
            serde_json::from_slice(&to_bytes(req_login.into_body(), 1024).await.unwrap()).unwrap();
        assert_eq!(req_login_json["requireLogin"], true);

        // Seed API key + provider via authenticated session.
        let login_res = login(&router, PASSWORD).await;
        let cookie = cookie_from(&login_res);
        let csrf = csrf_for(&router, &cookie).await;

        let unauth_models = router
            .clone()
            .oneshot(production_request(
                Method::PUT,
                "/api/models",
                r#"{"alias":"fast","model":"openai/gpt-4o-mini"}"#,
            ))
            .await
            .unwrap();
        assert_eq!(unauth_models.status(), StatusCode::UNAUTHORIZED);

        // T0.10 alias ordering fix via PUT /api/models: alias="fast" -> model="openai/gpt-4o-mini".
        let mut put_alias = production_request(
            Method::PUT,
            "/api/models",
            r#"{"alias":"fast","model":"openai/gpt-4o-mini"}"#,
        );
        put_alias
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        put_alias
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        let put_alias_res = router.clone().oneshot(put_alias).await.unwrap();
        assert_eq!(put_alias_res.status(), StatusCode::OK);
        assert_eq!(
            db.get_alias("fast").await.unwrap().as_deref(),
            Some("openai/gpt-4o-mini")
        );
        assert_eq!(db.get_alias("openai/gpt-4o-mini").await.unwrap(), None);

        // Create API key via /api/keys and ensure plaintext key is never leaked on GET /api/keys or /api/keys/{id}.
        let mut create_key = production_request(
            Method::POST,
            "/api/keys",
            r#"{"id":"k-p5","name":"Compat Key","plaintextKey":"sk-compat-key"}"#,
        );
        create_key
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        create_key
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        assert_eq!(
            router.clone().oneshot(create_key).await.unwrap().status(),
            StatusCode::CREATED
        );

        let keys_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/keys")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(keys_res.status(), StatusCode::OK);
        let keys_body = String::from_utf8(
            to_bytes(keys_res.into_body(), 16 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(!keys_body.contains("sk-compat-key"));

        // Create provider via /api/providers and verify GET /api/providers + GET /api/providers/{id} redact credentials.
        let mut create_provider = production_request(
            Method::POST,
            "/api/providers",
            &json!({
                "id": "prov-p5",
                "provider": "openai-responses",
                "authType": "apikey",
                "name": "Compat OpenAI",
                "priority": 1,
                "isActive": true,
                "data": {
                    "apiKey": "sk-upstream-secret-p5",
                    "baseUrl": format!("http://public.example.test:{port}/v1")
                }
            })
            .to_string(),
        );
        create_provider
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        create_provider
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        let cp_res = router.clone().oneshot(create_provider).await.unwrap();
        assert_eq!(cp_res.status(), StatusCode::CREATED);
        let cp_text = String::from_utf8(
            to_bytes(cp_res.into_body(), 16 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(!cp_text.contains("sk-upstream-secret-p5"));

        // /v1/messages/count_tokens requires API key, rejects invalid JSON (400), computes ceil(chars / 4).
        let ct_unauth = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v1/messages/count_tokens")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from("{invalid"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ct_unauth.status(), StatusCode::UNAUTHORIZED);

        let ct_bad = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v1/messages/count_tokens")
                    .header(AUTHORIZATION, "Bearer sk-compat-key")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from("{invalid"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ct_bad.status(), StatusCode::BAD_REQUEST);

        let raw_payload =
            r#"{"model":"claude-sonnet","messages":[{"role":"user","content":"hello world"}]}"#;
        let expected_tokens = raw_payload.len().div_ceil(4);
        let ct_ok = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/messages/count_tokens")
                    .header("x-api-key", "sk-compat-key")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(raw_payload))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ct_ok.status(), StatusCode::OK);
        let ct_json: Value =
            serde_json::from_slice(&to_bytes(ct_ok.into_body(), 1024).await.unwrap()).unwrap();
        assert_eq!(ct_json["input_tokens"], expected_tokens);

        // /v1/web/fetch requires API key (401), blocks metadata/private IPs (400), allows validated outbound target.
        let wf_ssrf = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v1/web/fetch")
                    .header(AUTHORIZATION, "Bearer sk-compat-key")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"url":"http://169.254.169.254/latest/meta-data"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wf_ssrf.status(), StatusCode::BAD_REQUEST);

        let wf_ok = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/web/fetch")
                    .header(AUTHORIZATION, "Bearer sk-compat-key")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(
                        r#"{{"url":"http://public.example.test:{port}/doc"}}"#
                    )))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(wf_ok.status(), StatusCode::OK);
        let wf_json: Value =
            serde_json::from_slice(&to_bytes(wf_ok.into_body(), 16 * 1024).await.unwrap()).unwrap();
        assert_eq!(wf_json["body"], "fetched-public-doc");

        // /v1/responses/compact forwards cleanly via gateway execution & records usage detail.
        let compact_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v1/responses/compact")
                    .header(AUTHORIZATION, "Bearer sk-compat-key")
                    .header(CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"model":"openai-responses/gpt-4o","input":"hi"}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(compact_res.status(), StatusCode::OK);

        // /api/usage/request-details returns sanitized details.
        let details_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/usage/request-details")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(details_res.status(), StatusCode::OK);
        let details_text = String::from_utf8(
            to_bytes(details_res.into_body(), 16 * 1024)
                .await
                .unwrap()
                .to_vec(),
        )
        .unwrap();
        assert!(!details_text.contains("sk-compat-key"));

        // Verify /v1, /v1/models/info, /v1beta/models, /api/models, and CRUD updates/deletes.
        for uri in ["/v1", "/api/v1", "/v1/models/info", "/v1beta/models"] {
            let unauth = router
                .clone()
                .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
                .await
                .unwrap();
            assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
            let ok = router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(uri)
                        .header(AUTHORIZATION, "Bearer sk-compat-key")
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(ok.status(), StatusCode::OK);
        }

        // Proxy pools CRUD + SSRF enforcement + usage stats/history.
        let mut ssrf_pool = production_request(
            Method::POST,
            "/api/proxy-pools",
            r#"{"id":"pool-bad","isActive":true,"data":{"proxyUrl":"http://127.0.0.1:8080"}}"#,
        );
        ssrf_pool
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        ssrf_pool
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        assert_eq!(
            router.clone().oneshot(ssrf_pool).await.unwrap().status(),
            StatusCode::BAD_REQUEST
        );

        let mut ok_pool = production_request(
            Method::POST,
            "/api/proxy-pools",
            &format!(
                r#"{{"id":"pool-1","isActive":true,"data":{{"proxyUrl":"http://public.example.test:{port}/proxy"}}}}"#
            ),
        );
        ok_pool
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        ok_pool
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        assert_eq!(
            router.clone().oneshot(ok_pool).await.unwrap().status(),
            StatusCode::CREATED
        );

        let mut del_alias = production_request(Method::DELETE, "/api/models/alias?alias=fast", "");
        del_alias
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        del_alias
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        assert_eq!(
            router.clone().oneshot(del_alias).await.unwrap().status(),
            StatusCode::OK
        );

        for uri in [
            "/api/models",
            "/api/providers",
            "/api/providers/prov-p5",
            "/api/proxy-pools",
            "/api/proxy-pools/pool-1",
            "/api/keys/k-p5",
            "/api/usage/stats",
            "/api/usage/history",
        ] {
            let res = router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(uri)
                        .header(COOKIE, &cookie)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(res.status(), StatusCode::OK, "failed on {uri}");
        }

        handle.abort();
        db.close().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn put_updates_preserve_existing_sealed_secrets_and_seal_new_secrets() {
        use crate::outbound::StaticDnsResolver;
        use std::net::Ipv4Addr;

        let root = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-p9-secret-preserve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let db = Arc::new(Database::open(&root).await.unwrap());
        db.migrate().await.unwrap();
        let keys: Arc<dyn ExternalKeyProvider> =
            Arc::new(crate::keys::InMemoryKeyProvider::single(1, [0x67u8; 32]).unwrap());
        let config = auth_config(CookieTransport::LoopbackHttp);
        let clock = Arc::new(ManualClock::new(1_765_330_000));

        let dns = Arc::new(StaticDnsResolver::new(vec![(
            "public.example.test".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
        )]));
        let outbound = Arc::new(OutboundClient::new(dns).unwrap());
        let router = production_router_with_outbound(
            Some(config),
            Some(db.clone()),
            Some(keys.clone()),
            outbound,
            clock,
        )
        .layer(axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:4312".parse::<SocketAddr>().unwrap(),
        ));
        let login_res = login(&router, PASSWORD).await;
        let cookie = cookie_from(&login_res);
        let csrf = csrf_for(&router, &cookie).await;

        // 1. Create provider connection with secret apiKey.
        let mut create_conn = production_request(
            Method::POST,
            "/api/providers",
            r#"{"id":"conn-p9","provider":"openai","authType":"apikey","name":"Initial","priority":1,"isActive":true,"data":{"baseUrl":"https://public.example.test/v1","apiKey":"sk-initial-secret"}}"#,
        );
        create_conn
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        create_conn
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        let create_conn_res = router.clone().oneshot(create_conn).await.unwrap();
        assert_eq!(create_conn_res.status(), StatusCode::CREATED);
        let create_conn_json = response_json(create_conn_res).await;
        assert_eq!(
            create_conn_json["connection"]["data"]["apiKey"],
            "[REDACTED]"
        );
        let raw_conn_initial = db
            .get_provider_connection_raw_data("conn-p9")
            .await
            .unwrap()
            .unwrap();
        let sealed_conn_initial = raw_conn_initial["apiKey"].as_str().unwrap().to_owned();
        assert!(sealed_conn_initial.starts_with("rtxe:v1:"));

        // 2. Partial PUT omitting apiKey preserves sealed ciphertext & decryptable secret.
        let mut put_conn_partial = production_request(
            Method::PUT,
            "/api/providers/conn-p9",
            r#"{"provider":"openai","authType":"apikey","name":"Renamed","priority":3,"isActive":false,"data":{"baseUrl":"https://public.example.test/v2"}}"#,
        );
        put_conn_partial
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        put_conn_partial
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        let put_conn_res = router.clone().oneshot(put_conn_partial).await.unwrap();
        assert_eq!(put_conn_res.status(), StatusCode::OK);
        let put_conn_json = response_json(put_conn_res).await;
        assert_eq!(put_conn_json["connection"]["name"], "Renamed");
        assert_eq!(put_conn_json["connection"]["priority"], 3);
        assert_eq!(put_conn_json["connection"]["isActive"], false);
        assert_eq!(put_conn_json["connection"]["data"]["apiKey"], "[REDACTED]");

        let raw_conn_after = db
            .get_provider_connection_raw_data("conn-p9")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(raw_conn_after["apiKey"], sealed_conn_initial);
        let dec_conn = db
            .get_provider_connection_decrypted(keys.as_ref(), "conn-p9", false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(dec_conn.data["apiKey"], "sk-initial-secret");

        // 3. PUT with a new non-empty apiKey replaces & re-seals cleanly.
        let mut put_conn_rotate = production_request(
            Method::PUT,
            "/api/providers/conn-p9",
            r#"{"provider":"openai","authType":"apikey","name":"Rotated","priority":2,"isActive":true,"data":{"baseUrl":"https://public.example.test/v2","apiKey":"sk-rotated-secret"}}"#,
        );
        put_conn_rotate
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        put_conn_rotate
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        let put_conn_rot_res = router.clone().oneshot(put_conn_rotate).await.unwrap();
        assert_eq!(put_conn_rot_res.status(), StatusCode::OK);
        let raw_conn_rot = db
            .get_provider_connection_raw_data("conn-p9")
            .await
            .unwrap()
            .unwrap();
        assert_ne!(raw_conn_rot["apiKey"], sealed_conn_initial);
        let dec_conn_rot = db
            .get_provider_connection_decrypted(keys.as_ref(), "conn-p9", false)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(dec_conn_rot.data["apiKey"], "sk-rotated-secret");

        // 4. Proxy pool POST seals password at rest, and partial PUT preserves sealed password.
        let mut create_pool = production_request(
            Method::POST,
            "/api/proxy-pools",
            r#"{"id":"pool-p9","isActive":true,"testStatus":"ok","data":{"proxyUrl":"https://public.example.test:8443/proxy","password":"pool-initial-secret"}}"#,
        );
        create_pool
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        create_pool
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        let create_pool_res = router.clone().oneshot(create_pool).await.unwrap();
        assert_eq!(create_pool_res.status(), StatusCode::CREATED);
        let create_pool_json = response_json(create_pool_res).await;
        assert_eq!(
            create_pool_json["proxyPool"]["data"]["password"],
            "[REDACTED]"
        );
        let raw_pool_initial = db
            .get_proxy_pool_raw_data("pool-p9")
            .await
            .unwrap()
            .unwrap();
        let sealed_pool_initial = raw_pool_initial["password"].as_str().unwrap().to_owned();
        assert!(sealed_pool_initial.starts_with("rtxe:v1:"));

        let mut put_pool_partial = production_request(
            Method::PUT,
            "/api/proxy-pools/pool-p9",
            r#"{"isActive":false,"testStatus":"updated","data":{"proxyUrl":"https://public.example.test:8443/proxy2"}}"#,
        );
        put_pool_partial
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        put_pool_partial
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        let put_pool_res = router.clone().oneshot(put_pool_partial).await.unwrap();
        assert_eq!(put_pool_res.status(), StatusCode::OK);
        let put_pool_json = response_json(put_pool_res).await;
        assert_eq!(put_pool_json["proxyPool"]["isActive"], false);
        assert_eq!(put_pool_json["proxyPool"]["testStatus"], "updated");
        assert_eq!(put_pool_json["proxyPool"]["data"]["password"], "[REDACTED]");

        let raw_pool_after = db
            .get_proxy_pool_raw_data("pool-p9")
            .await
            .unwrap()
            .unwrap();
        assert_eq!(raw_pool_after["password"], sealed_pool_initial);

        // 5. Proxy pool PUT with a new password replaces and re-seals cleanly.
        let mut put_pool_rotate = production_request(
            Method::PUT,
            "/api/proxy-pools/pool-p9",
            r#"{"isActive":true,"testStatus":"ok","data":{"proxyUrl":"https://public.example.test:8443/proxy2","password":"pool-new-secret"}}"#,
        );
        put_pool_rotate
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        put_pool_rotate
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        let put_pool_rot_res = router.clone().oneshot(put_pool_rotate).await.unwrap();
        assert_eq!(put_pool_rot_res.status(), StatusCode::OK);
        let raw_pool_rot = db
            .get_proxy_pool_raw_data("pool-p9")
            .await
            .unwrap()
            .unwrap();
        assert_ne!(raw_pool_rot["password"], sealed_pool_initial);
        let mut opened_pool = raw_pool_rot.clone();
        crate::storage::open_sensitive_json_fields(&mut opened_pool, keys.as_ref(), false).unwrap();
        assert_eq!(opened_pool["password"], "pool-new-secret");

        db.close().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn proxy_pool_probe_gateway_proxy_tunnel_and_pricing_metering_work_end_to_end() {
        use crate::outbound::{OutboundClientConfig, StaticDnsResolver};
        use std::net::Ipv4Addr;
        use tokio::{
            io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
            net::TcpListener,
        };

        let root = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-p11-proxy-pricing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let db = Arc::new(Database::open(&root).await.unwrap());
        db.migrate().await.unwrap();
        let keys: Arc<dyn ExternalKeyProvider> =
            Arc::new(crate::keys::InMemoryKeyProvider::single(1, [0x78u8; 32]).unwrap());
        let config = auth_config(CookieTransport::LoopbackHttp);
        let clock = Arc::new(ManualClock::new(1_765_360_000));

        // Upstream OpenAI-compatible mock server returning token usage for cost calculation.
        let upstream_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let upstream_port = upstream_listener.local_addr().unwrap().port();
        let h_up = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = upstream_listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 2048];
                    let _ = sock.read(&mut buf).await;
                    let body = json!({
                        "id": "chatcmpl-p11",
                        "object": "chat.completion",
                        "model": "gpt-4o-mini",
                        "choices": [{
                            "index": 0,
                            "message": { "role": "assistant", "content": "via proxy ok" },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 1000, "completion_tokens": 500, "total_tokens": 1500 }
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });

        // HTTP CONNECT proxy mock server verifying Proxy-Authorization header.
        let proxy_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let proxy_port = proxy_listener.local_addr().unwrap().port();
        let h_proxy = tokio::spawn(async move {
            loop {
                let Ok((sock, _)) = proxy_listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut reader = BufReader::new(sock);
                    let mut req_line = String::new();
                    if reader.read_line(&mut req_line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    let mut saw_auth = None;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).await.unwrap_or(0) == 0 || line == "\r\n" {
                            break;
                        }
                        if let Some((k, v)) = line.split_once(':')
                            && k.trim().eq_ignore_ascii_case("proxy-authorization")
                        {
                            saw_auth = Some(v.trim().to_owned());
                        }
                    }
                    let mut client_sock = reader.into_inner();
                    if saw_auth.as_deref() != Some("Basic cG9vbC11OnBvb2wtc3VwZXItc2VjcmV0") {
                        let _ = client_sock
                            .write_all(b"HTTP/1.1 407 Proxy Auth Required\r\n\r\n")
                            .await;
                        return;
                    }
                    if req_line.starts_with("CONNECT ") {
                        let _ = client_sock
                            .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                            .await;
                        if let Ok(mut up_sock) =
                            tokio::net::TcpStream::connect(("127.0.0.1", upstream_port)).await
                        {
                            let _ =
                                tokio::io::copy_bidirectional(&mut client_sock, &mut up_sock).await;
                        }
                    }
                });
            }
        });

        let dns = Arc::new(StaticDnsResolver::new(vec![
            (
                "upstream.example.test".to_owned(),
                vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            ),
            (
                "proxy.example.test".to_owned(),
                vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
            ),
        ]));
        let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
            dns,
            OutboundClientConfig::default(),
            vec![upstream_port, proxy_port],
        ));
        let router = production_router_with_outbound(
            Some(config),
            Some(db.clone()),
            Some(keys.clone()),
            outbound,
            clock,
        )
        .layer(axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:4319".parse::<SocketAddr>().unwrap(),
        ));

        let login_res = login(&router, PASSWORD).await;
        let cookie = cookie_from(&login_res);
        let csrf = csrf_for(&router, &cookie).await;

        // 1. Seed proxy pool & test via POST /api/proxy-pools/{id}/test.
        let mut create_pool = production_request(
            Method::POST,
            "/api/proxy-pools",
            &format!(
                r#"{{"id":"pool-live","isActive":true,"data":{{"proxyUrl":"http://proxy.example.test:{proxy_port}","username":"pool-u","password":"pool-super-secret"}}}}"#
            ),
        );
        create_pool
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        create_pool
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        assert_eq!(
            router.clone().oneshot(create_pool).await.unwrap().status(),
            StatusCode::CREATED
        );

        let mut test_pool = production_request(
            Method::POST,
            "/api/proxy-pools/pool-live/test",
            &format!(r#"{{"targetUrl":"http://upstream.example.test:{upstream_port}"}}"#),
        );
        test_pool
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        test_pool
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        let test_pool_res = router.clone().oneshot(test_pool).await.unwrap();
        assert_eq!(test_pool_res.status(), StatusCode::OK);
        let test_pool_json = response_json(test_pool_res).await;
        assert_eq!(test_pool_json["valid"], true);
        assert_eq!(test_pool_json["testStatus"], "ok");
        assert_eq!(
            test_pool_json["proxyPool"]["data"]["password"],
            "[REDACTED]"
        );

        // 2. Pricing GET / PATCH / DELETE.
        let mut patch_pricing = production_request(
            Method::PATCH,
            "/api/pricing",
            r#"{"rates":{"openai/gpt-4o-mini":{"input":2.0,"output":4.0}}}"#,
        );
        patch_pricing
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        patch_pricing
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        let patch_res = router.clone().oneshot(patch_pricing).await.unwrap();
        assert_eq!(patch_res.status(), StatusCode::OK);
        let patch_json = response_json(patch_res).await;
        assert_eq!(patch_json["overrides"]["openai/gpt-4o-mini"]["input"], 2.0);

        // 3. Execute dashboard chat through the active proxy pool and verify metered cost > 0.
        let mut create_conn = production_request(
            Method::POST,
            "/api/providers",
            &format!(
                r#"{{"id":"conn-proxy","provider":"openai","authType":"apikey","name":"Proxied","priority":1,"isActive":true,"data":{{"baseUrl":"http://upstream.example.test:{upstream_port}/v1","apiKey":"sk-up"}}}}"#
            ),
        );
        create_conn
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        create_conn
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        assert_eq!(
            router.clone().oneshot(create_conn).await.unwrap().status(),
            StatusCode::CREATED
        );

        let mut chat_req = production_request(
            Method::POST,
            "/api/dashboard/chat/completions",
            r#"{"model":"openai/gpt-4o-mini","messages":[{"role":"user","content":"hi"}],"stream":false}"#,
        );
        chat_req
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        chat_req
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        let chat_res = router.clone().oneshot(chat_req).await.unwrap();
        assert_eq!(chat_res.status(), StatusCode::OK);
        let chat_json = response_json(chat_res).await;
        assert_eq!(
            chat_json["choices"][0]["message"]["content"],
            "via proxy ok"
        );

        let usage_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/usage/stats")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(usage_res.status(), StatusCode::OK);
        let usage_json = response_json(usage_res).await;
        let total_cost = usage_json["totalCost"].as_f64().unwrap();
        // (1000 * 2.0 + 500 * 4.0) / 1_000_000 = 0.004
        assert!((total_cost - 0.004).abs() < 1e-9);

        let mut del_pricing = production_request(
            Method::DELETE,
            "/api/pricing?model=openai%2Fgpt-4o-mini",
            "",
        );
        del_pricing
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        del_pricing
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        let del_res = router.clone().oneshot(del_pricing).await.unwrap();
        assert_eq!(del_res.status(), StatusCode::OK);

        h_proxy.abort();
        h_up.abort();
        db.close().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn database_import_9router_routes_prefix_combo_end_to_end() {
        use crate::outbound::{OutboundClientConfig, StaticDnsResolver};
        use crate::security::REDACTED;
        use std::net::Ipv4Addr;
        use tokio::{
            io::{AsyncReadExt, AsyncWriteExt},
            net::TcpListener,
        };

        let root = std::fs::canonicalize(std::env::temp_dir())
            .unwrap()
            .join(format!("routrix-p12-9router-api-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let db = Arc::new(Database::open(&root).await.unwrap());
        db.migrate().await.unwrap();
        let keys: Arc<dyn ExternalKeyProvider> =
            Arc::new(crate::keys::InMemoryKeyProvider::single(1, [0x91u8; 32]).unwrap());
        let config = auth_config(CookieTransport::LoopbackHttp);
        let clock = Arc::new(ManualClock::new(1_765_400_000));

        let upstream_listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let upstream_port = upstream_listener.local_addr().unwrap().port();
        let h_up = tokio::spawn(async move {
            loop {
                let Ok((mut sock, _)) = upstream_listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = [0u8; 4096];
                    let read_len = sock.read(&mut buf).await.unwrap_or(0);
                    let req_text = String::from_utf8_lossy(&buf[..read_len]);
                    let has_expected_model = req_text.contains("\"wz/deepseek-v4.1-flash\"");
                    let body = json!({
                        "id": "chatcmpl-9router-import",
                        "object": "chat.completion",
                        "model": "wz/deepseek-v4.1-flash",
                        "choices": [{
                            "index": 0,
                            "message": {
                                "role": "assistant",
                                "content": if has_expected_model { "prefix ok" } else { "wrong model" }
                            },
                            "finish_reason": "stop"
                        }],
                        "usage": { "prompt_tokens": 10, "completion_tokens": 5, "total_tokens": 15 }
                    })
                    .to_string();
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                    let _ = sock.shutdown().await;
                });
            }
        });

        let dns = Arc::new(StaticDnsResolver::new(vec![(
            "upstream.example.test".to_owned(),
            vec![IpAddr::V4(Ipv4Addr::LOCALHOST)],
        )]));
        let outbound = Arc::new(OutboundClient::for_test_loopback_ports(
            dns,
            OutboundClientConfig::default(),
            vec![upstream_port],
        ));
        let router = production_router_with_outbound(
            Some(config),
            Some(db.clone()),
            Some(keys.clone()),
            outbound,
            clock,
        )
        .layer(axum::extract::connect_info::MockConnectInfo(
            "127.0.0.1:4320".parse::<SocketAddr>().unwrap(),
        ));

        let login_res = login(&router, PASSWORD).await;
        let cookie = cookie_from(&login_res);
        let csrf = csrf_for(&router, &cookie).await;

        let import_body = json!({
            "settings": {
                "password": "$2b$10$legacybcryptpasswordplaceholder",
                "fallbackStrategy": "round-robin"
            },
            "providerConnections": [{
                "id": "conn-weize",
                "provider": "openai-compatible-chat-5963",
                "authType": "apikey",
                "name": "premkey",
                "priority": 1,
                "isActive": true,
                "apiKey": "weize-upstream-secret",
                "providerSpecificData": {
                    "prefix": "weize",
                    "baseUrl": format!("http://upstream.example.test:{upstream_port}/v1"),
                    "connectionProxyEnabled": false,
                    "connectionProxyUrl": ""
                }
            }],
            "providerNodes": [{
                "id": "openai-compatible-chat-5963",
                "type": "openai-compatible",
                "name": "Weize Router",
                "prefix": "weize",
                "baseUrl": format!("http://upstream.example.test:{upstream_port}/v1")
            }],
            "proxyPools": [],
            "apiKeys": [{
                "id": "key-1",
                "key": "sk-9router-client-1",
                "name": "MacHost",
                "isActive": true,
                "access": { "restricted": true, "allow": ["Fast", "weize/*"] }
            }],
            "combos": [{
                "id": "combo-fast",
                "name": "Fast",
                "kind": null,
                "models": ["weize/wz/deepseek-v4.1-flash"]
            }],
            "modelAliases": { "quick": "Fast" },
            "customModels": [{ "id": "wz/deepseek-v4.1-flash", "name": "wz/deepseek-v4.1-flash" }],
            "pricing": {}
        });

        let mut import_req = production_request(
            Method::POST,
            "/api/settings/database",
            &import_body.to_string(),
        );
        import_req
            .headers_mut()
            .insert(COOKIE, HeaderValue::from_str(&cookie).unwrap());
        import_req
            .headers_mut()
            .insert(CSRF_HEADER, HeaderValue::from_str(&csrf).unwrap());
        import_req
            .headers_mut()
            .insert(REAUTH_PASSWORD_HEADER, HeaderValue::from_static(PASSWORD));
        let import_res = router.clone().oneshot(import_req).await.unwrap();
        assert_eq!(import_res.status(), StatusCode::OK);

        let providers_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/providers")
                    .header(COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(providers_res.status(), StatusCode::OK);
        let providers_json = response_json(providers_res).await;
        assert_eq!(providers_json["connections"][0]["data"]["apiKey"], REDACTED);

        let chat_req = Request::builder()
            .method(Method::POST)
            .uri("/v1/chat/completions")
            .header(AUTHORIZATION, "Bearer sk-9router-client-1")
            .header(CONTENT_TYPE, "application/json")
            .body(Body::from(
                r#"{"model":"Fast","messages":[{"role":"user","content":"hi"}]}"#,
            ))
            .unwrap();
        let chat_res = router.clone().oneshot(chat_req).await.unwrap();
        assert_eq!(chat_res.status(), StatusCode::OK);
        let chat_json = response_json(chat_res).await;
        assert_eq!(chat_json["choices"][0]["message"]["content"], "prefix ok");

        h_up.abort();
        db.close().await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn production_refresh_rotates_renews_expired_session_and_revokes_on_replay_or_logout() {
        let clock = Arc::new(ManualClock::new(10_000));
        let config = auth_config(CookieTransport::LoopbackHttp);
        let refresh_lifetime = config.refresh_lifetime_secs();
        let router = production_test_router(config, clock.clone(), "127.0.0.1:3099");

        let login_res = login(&router, PASSWORD).await;
        assert_eq!(login_res.status(), StatusCode::OK);
        let set_cookies: Vec<String> = login_res
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .map(|value| value.to_str().unwrap().to_owned())
            .collect();
        assert_eq!(set_cookies.len(), 2);
        assert!(set_cookies[0].starts_with("routrix_session="));
        assert!(set_cookies[1].starts_with("routrix_refresh="));
        let session_1 = set_cookies[0].split(';').next().unwrap().to_owned();
        let refresh_1 = set_cookies[1].split(';').next().unwrap().to_owned();

        // Advance past session lifetime, before refresh lifetime.
        clock.set(10_000 + MIN_SESSION_LIFETIME_SECS);
        let expired_session_res = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/auth/session")
                    .header(COOKIE, &session_1)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(expired_session_res.status(), StatusCode::UNAUTHORIZED);
        let cleared_only_session: Vec<String> = expired_session_res
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .map(|value| value.to_str().unwrap().to_owned())
            .collect();
        assert_eq!(cleared_only_session.len(), 1);
        assert!(cleared_only_session[0].starts_with("routrix_session=;"));

        // Cross-origin refresh must fail without rotating.
        let mut cross_origin_refresh = production_request(Method::POST, "/api/auth/refresh", "");
        cross_origin_refresh
            .headers_mut()
            .insert(ORIGIN, "https://evil.invalid".parse().unwrap());
        cross_origin_refresh
            .headers_mut()
            .insert(COOKIE, refresh_1.parse().unwrap());
        assert_eq!(
            router
                .clone()
                .oneshot(cross_origin_refresh)
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );

        // Valid same-origin refresh succeeds and rotates both cookies.
        let mut refresh_req = production_request(Method::POST, "/api/auth/refresh", "");
        refresh_req
            .headers_mut()
            .insert(COOKIE, refresh_1.parse().unwrap());
        let refresh_res = router.clone().oneshot(refresh_req).await.unwrap();
        assert_eq!(refresh_res.status(), StatusCode::OK);
        let refreshed_cookies: Vec<String> = refresh_res
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .map(|value| value.to_str().unwrap().to_owned())
            .collect();
        assert_eq!(refreshed_cookies.len(), 2);
        let session_2 = refreshed_cookies[0].split(';').next().unwrap().to_owned();
        let refresh_2 = refreshed_cookies[1].split(';').next().unwrap().to_owned();
        assert_ne!(session_2, session_1);
        assert_ne!(refresh_2, refresh_1);

        assert_eq!(
            router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/auth/session")
                        .header(COOKIE, &session_2)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap()
                .status(),
            StatusCode::OK
        );

        // Replaying the already-rotated refresh_1 must fail, clear both cookies, and revoke family (including session_2 & refresh_2).
        let mut replay_req = production_request(Method::POST, "/api/auth/refresh", "");
        replay_req
            .headers_mut()
            .insert(COOKIE, refresh_1.parse().unwrap());
        let replay_res = router.clone().oneshot(replay_req).await.unwrap();
        assert_eq!(replay_res.status(), StatusCode::UNAUTHORIZED);
        let replay_clears: Vec<String> = replay_res
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .map(|value| value.to_str().unwrap().to_owned())
            .collect();
        assert_eq!(replay_clears.len(), 2);

        assert_eq!(
            router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri("/api/auth/session")
                        .header(COOKIE, &session_2)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );
        let mut stolen_follow = production_request(Method::POST, "/api/auth/refresh", "");
        stolen_follow
            .headers_mut()
            .insert(COOKIE, refresh_2.parse().unwrap());
        assert_eq!(
            router
                .clone()
                .oneshot(stolen_follow)
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );

        // Fresh login -> logout revokes refresh token too, and expired refresh token fails.
        let login2 = login(&router, PASSWORD).await;
        let login2_cookies: Vec<String> = login2
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .map(|value| value.to_str().unwrap().to_owned())
            .collect();
        let s3 = login2_cookies[0].split(';').next().unwrap().to_owned();
        let r3 = login2_cookies[1].split(';').next().unwrap().to_owned();
        let csrf3 = csrf_for(&router, &s3).await;
        let mut logout_req = production_request(Method::POST, "/api/auth/logout", "");
        logout_req.headers_mut().insert(COOKIE, s3.parse().unwrap());
        logout_req
            .headers_mut()
            .insert(CSRF_HEADER, csrf3.parse().unwrap());
        let logout_res = router.clone().oneshot(logout_req).await.unwrap();
        assert_eq!(logout_res.status(), StatusCode::OK);
        assert_eq!(logout_res.headers().get_all(SET_COOKIE).iter().count(), 2);

        let mut after_logout_refresh = production_request(Method::POST, "/api/auth/refresh", "");
        after_logout_refresh
            .headers_mut()
            .insert(COOKIE, r3.parse().unwrap());
        assert_eq!(
            router
                .clone()
                .oneshot(after_logout_refresh)
                .await
                .unwrap()
                .status(),
            StatusCode::UNAUTHORIZED
        );

        // Expired refresh token is rejected.
        let login3 = login(&router, PASSWORD).await;
        let r4 = login3
            .headers()
            .get_all(SET_COOKIE)
            .iter()
            .nth(1)
            .unwrap()
            .to_str()
            .unwrap()
            .split(';')
            .next()
            .unwrap()
            .to_owned();
        clock.set(10_000 + MIN_SESSION_LIFETIME_SECS + refresh_lifetime);
        let mut expired_refresh = production_request(Method::POST, "/api/auth/refresh", "");
        expired_refresh
            .headers_mut()
            .insert(COOKIE, r4.parse().unwrap());
        assert_eq!(
            router.oneshot(expired_refresh).await.unwrap().status(),
            StatusCode::UNAUTHORIZED
        );
    }
}
