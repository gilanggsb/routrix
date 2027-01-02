//! Typed synthetic API boundary for T3.
//!
//! Dashboard authentication is an explicit synthetic domain distinct from the
//! CLI-token domain. Production wiring has no fixture responder and fails
//! closed. No provider, network, environment, session, or re-auth behavior is
//! implemented or claimed.

use std::{net::SocketAddr, path::PathBuf, sync::Arc};

use axum::{
    Router,
    routing::{delete, get, patch, post, put},
};

use crate::{
    auth::AuthConfig,
    db::Database,
    features::{
        auth::handlers::{
            change_password_route, csrf_route, login_route, logout_route, refresh_route,
            session_route,
        },
        console_log::{
            console_logs_clear_route, console_logs_get_route, console_logs_stream_route,
        },
        gateway::handlers::{
            production_chat_route, v1_chat_completions_route, v1_messages_count_tokens_route,
            v1_messages_route, v1_responses_compact_route, v1_responses_route, v1_root_route,
            v1_web_fetch_route,
        },
        keys::{
            api_keys_delete_id_route, api_keys_get_id_route, api_keys_get_route,
            api_keys_post_route, api_keys_put_id_route,
        },
        models::{
            combos_delete_id_route, combos_get_id_route, combos_get_route, combos_post_route,
            combos_put_id_route, models_get_route, production_alias_delete_path_route,
            production_alias_delete_route, production_alias_get_route, production_alias_put_route,
            production_aliases_bulk_delete_route, v1_models_info_route, v1_models_route,
            v1beta_models_route,
        },
        monitoring::{
            history::{monitoring_history_delete_route, monitoring_history_get_route},
            monitoring_stream_route,
        },
        privacy::{
            findings_api::privacy_findings_route, handlers::privacy_scan_route,
            rules_api::privacy_rules_route,
        },
        probe::{
            handlers::{
                probe_custom_models_route, probe_history_delete_route, probe_history_get_route,
                probe_library_get_route, probe_reference_get_route, probe_reference_refresh_route,
                probe_run_delete_route, probe_run_get_route, probe_run_sample_get_route,
                probe_runs_post_route,
            },
            scheduler::{ProbeReferenceCoordinator, spawn_probe_reference_scheduler},
            temp_key::sweep_orphan_probe_keys,
        },
        providers::{
            provider_env_delete_route, provider_env_get_route, provider_env_post_route,
            provider_env_put_route, provider_nodes_delete_id_route, provider_nodes_get_route,
            provider_nodes_post_route, provider_nodes_put_id_route, provider_nodes_validate_route,
            provider_prefix_put_route, providers_delete_id_route, providers_get_id_route,
            providers_get_route, providers_models_get_id_route, providers_post_route,
            providers_put_id_route, providers_validate_route,
        },
        proxy_pools::{
            proxy_pools_delete_id_route, proxy_pools_get_id_route, proxy_pools_get_route,
            proxy_pools_post_route, proxy_pools_put_id_route, proxy_pools_test_id_route,
        },
        settings::{
            database_export_route, database_import_route, health_route, require_login_route,
            settings_get_route, settings_patch_route,
        },
        system::{
            system_restart_route, system_update_apply_route, system_update_check_route,
            system_update_status_route, system_version_route,
        },
        usage::{
            pricing_delete_route, pricing_get_route, pricing_patch_route, pricing_sync_get_route,
            pricing_sync_post_route, spawn_pricing_sync_scheduler as start_pricing_sync_scheduler,
            usage_breakdown_route, usage_get_route, usage_history_route,
            usage_request_details_options_route, usage_request_details_route, usage_stats_route,
            usage_stream_route,
        },
    },
    keys::ExternalKeyProvider,
    outbound::OutboundClient,
    routes,
    shared::http::{
        ProductionState, production_state_with_outbound, production_state_with_persistence,
        production_state_with_persistence_and_monitoring, with_http_observability,
    },
    stream::StreamLimits,
};

#[cfg(feature = "e2e-fixture")]
pub use crate::shared::http::e2e_fixture_router;
pub use crate::shared::http::{
    AliasService, ApiError, BACKUP_PASSPHRASE_HEADER, CLI_TOKEN_HEADER, ChatCompletionsRequest,
    Clock, DASHBOARD_AUTH_HEADER, DashboardAuthVerifier, LOGIN_FAILURE_THRESHOLD,
    LOGIN_FAILURE_WINDOW_SECS, LOGIN_LOCKOUT_SECS, MAX_LOGIN_BODY_BYTES, ManualClock,
    PBKDF2_MAX_CONCURRENCY, REAUTH_PASSWORD_HEADER, REQUEST_ID_HEADER, ReauthCredential, RequestId,
    SystemClock, router, strict_reauth_credential,
};

pub(crate) fn production_router_from_state(state: ProductionState) -> Router {
    with_http_observability(
        auth_and_core_routes()
            .merge(provider_and_pool_routes())
            .merge(gateway_v1_routes())
            .merge(usage_combo_key_routes())
            .route(routes::MONITORING_STREAM, get(monitoring_stream_route))
            .route(
                routes::MONITORING_HISTORY,
                get(monitoring_history_get_route).delete(monitoring_history_delete_route),
            )
            .with_state(state),
    )
}

fn auth_and_core_routes() -> Router<ProductionState> {
    Router::new()
        .route(routes::API_HEALTH, get(health_route))
        .route(routes::SETTINGS_REQUIRE_LOGIN, get(require_login_route))
        .route(routes::AUTH_LOGIN, post(login_route))
        .route(routes::AUTH_SESSION, get(session_route))
        .route(routes::AUTH_REFRESH, post(refresh_route))
        .route(routes::AUTH_CSRF, get(csrf_route))
        .route(routes::AUTH_LOGOUT, post(logout_route))
        .route(routes::AUTH_PASSWORD, post(change_password_route))
        .route(
            routes::DASHBOARD_CHAT_COMPLETIONS,
            post(production_chat_route),
        )
        .route(routes::MODELS, get(models_get_route))
        .route(routes::MODELS, put(production_alias_put_route))
        .route(routes::MODELS_ALIAS, put(production_alias_put_route))
        .route(routes::MODELS_ALIAS, delete(production_alias_delete_route))
        .route(
            routes::MODELS_ALIAS_BULK_DELETE,
            post(production_aliases_bulk_delete_route),
        )
        .route(
            routes::MODELS_ALIAS_BY_NAME,
            get(production_alias_get_route).delete(production_alias_delete_path_route),
        )
        .route(routes::SETTINGS, get(settings_get_route))
        .route(routes::SETTINGS, patch(settings_patch_route))
        .route(routes::SETTINGS_DATABASE, get(database_export_route))
        .route(routes::SETTINGS_DATABASE, post(database_import_route))
        .route(routes::SYSTEM_RESTART, post(system_restart_route))
        .route(routes::SYSTEM_VERSION, get(system_version_route))
        .route(
            routes::SYSTEM_UPDATE,
            get(system_update_status_route).post(system_update_apply_route),
        )
        .route(routes::SYSTEM_UPDATE_CHECK, post(system_update_check_route))
        .route(routes::PRIVACY_SCAN, post(privacy_scan_route))
        .route(routes::PRIVACY_FINDINGS, get(privacy_findings_route))
        .route(routes::PRIVACY_RULES, get(privacy_rules_route))
        .route(routes::PROBE_CUSTOM_MODELS, post(probe_custom_models_route))
        .route(routes::PROBE_RUNS, post(probe_runs_post_route))
        .route(
            routes::PROBE_RUN_BY_ID,
            get(probe_run_get_route).delete(probe_run_delete_route),
        )
        .route(
            routes::PROBE_RUN_SAMPLE_BY_INDEX,
            get(probe_run_sample_get_route),
        )
        .route(
            routes::PROBE_HISTORY,
            get(probe_history_get_route).delete(probe_history_delete_route),
        )
        .route(routes::PROBE_REFERENCE, get(probe_reference_get_route))
        .route(
            routes::PROBE_REFERENCE_REFRESH,
            post(probe_reference_refresh_route),
        )
        .route(routes::PROBE_LIBRARY, get(probe_library_get_route))
}

fn provider_and_pool_routes() -> Router<ProductionState> {
    Router::new()
        .route(routes::PROVIDERS, get(providers_get_route))
        .route(routes::PROVIDERS, post(providers_post_route))
        .route(
            routes::PROVIDER_BY_ID,
            get(providers_get_id_route)
                .put(providers_put_id_route)
                .delete(providers_delete_id_route),
        )
        .route(
            routes::PROVIDER_MODELS_BY_ID,
            get(providers_models_get_id_route),
        )
        .route(
            routes::PROVIDER_PREFIX_BY_ID,
            put(provider_prefix_put_route),
        )
        .route(
            routes::PROVIDER_ENV,
            get(provider_env_get_route).post(provider_env_post_route),
        )
        .route(
            routes::PROVIDER_ENV_BY_NAME,
            put(provider_env_put_route).delete(provider_env_delete_route),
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
        .route(
            routes::PRICING_SYNC,
            get(pricing_sync_get_route).post(pricing_sync_post_route),
        )
}

fn gateway_v1_routes() -> Router<ProductionState> {
    Router::new()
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
}

fn usage_combo_key_routes() -> Router<ProductionState> {
    Router::new()
        .route(routes::USAGE, get(usage_get_route))
        .route(routes::USAGE_STATS, get(usage_stats_route))
        .route(routes::USAGE_STREAM, get(usage_stream_route))
        .route(
            routes::CONSOLE_LOGS,
            get(console_logs_get_route).delete(console_logs_clear_route),
        )
        .route(routes::CONSOLE_LOGS_STREAM, get(console_logs_stream_route))
        .route(routes::USAGE_HISTORY, get(usage_history_route))
        .route(routes::USAGE_BREAKDOWN, get(usage_breakdown_route))
        .route(
            routes::USAGE_REQUEST_DETAILS,
            get(usage_request_details_route),
        )
        .route(
            routes::USAGE_REQUEST_DETAILS_OPTIONS,
            get(usage_request_details_options_route),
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
    production_router_with_persistence_and_auth_path(config, None, db, keys, clock)
}

/// Test-only: the router plus a handle to the state it serves.
#[cfg(test)]
pub(crate) fn production_router_and_state_for_test(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    clock: Arc<dyn Clock>,
) -> (Router, ProductionState) {
    let state = production_state_with_persistence(config, db, keys, clock);
    (production_router_from_state(state.clone()), state)
}

pub fn production_router_with_persistence_and_auth_path(
    config: Option<AuthConfig>,
    auth_config_path: Option<PathBuf>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    clock: Arc<dyn Clock>,
) -> Router {
    production_router_with_trusted_proxy(config, auth_config_path, db, keys, clock, false)
}

/// Like [`production_router_with_persistence_and_auth_path`], with the opt-in
/// to read the client IP from `CF-Connecting-IP` when the TCP peer is loopback.
pub fn production_router_with_trusted_proxy(
    config: Option<AuthConfig>,
    auth_config_path: Option<PathBuf>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    clock: Arc<dyn Clock>,
    trust_cf_connecting_ip: bool,
) -> Router {
    production_router_with_client_ip_policy(
        config,
        auth_config_path,
        db,
        keys,
        clock,
        trust_cf_connecting_ip,
        crate::shared::http::TrustedProxies::default(),
    )
}

/// Like [`production_router_with_trusted_proxy`], plus reverse proxies whose
/// `X-Forwarded-For` header names the client for the login lockout.
pub fn production_router_with_client_ip_policy(
    config: Option<AuthConfig>,
    auth_config_path: Option<PathBuf>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    clock: Arc<dyn Clock>,
    trust_cf_connecting_ip: bool,
    trusted_proxies: crate::shared::http::TrustedProxies,
) -> Router {
    production_router_with_client_ip_policy_and_connections(
        config,
        auth_config_path,
        db,
        keys,
        clock,
        trust_cf_connecting_ip,
        trusted_proxies,
        None,
        None,
        StreamLimits::default(),
        None,
    )
}

/// Tracker, health probe, and persistence coordinator that enable monitoring.
pub type MonitoringParts = (
    Arc<crate::shared::http::MonitoringTracker>,
    Arc<crate::features::monitoring::HealthProbe>,
    Arc<dyn crate::features::monitoring::persistence::PersistenceCoordinator>,
);

#[allow(clippy::too_many_arguments)]
pub fn production_router_with_client_ip_policy_and_connections(
    config: Option<AuthConfig>,
    auth_config_path: Option<PathBuf>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    clock: Arc<dyn Clock>,
    trust_cf_connecting_ip: bool,
    trusted_proxies: crate::shared::http::TrustedProxies,
    active_connections: Option<Arc<std::sync::atomic::AtomicUsize>>,
    monitoring: Option<MonitoringParts>,
    stream_limits: StreamLimits,
    restart: Option<Arc<crate::features::system::RestartController>>,
) -> Router {
    let mut state = match monitoring {
        Some((tracker, health, coordinator)) => production_state_with_persistence_and_monitoring(
            config,
            db,
            keys,
            clock,
            Some((tracker, health)),
        )
        .with_monitoring_persistence(coordinator),
        None => production_state_with_persistence(config, db, keys, clock),
    }
    .with_trust_cf_connecting_ip(trust_cf_connecting_ip)
    .with_trusted_proxies(trusted_proxies)
    .with_stream_limits(stream_limits);
    if let Some(counter) = active_connections {
        state = state.with_active_connections(counter);
    }
    if let Some(controller) = restart {
        state = state.with_restart(controller);
    }
    if let Some(path) = auth_config_path {
        state = state.with_auth_config_path(path);
    }
    crate::features::monitoring::heap_trim::spawn_idle_trim(&state.live_usage);
    production_router_from_state(state)
}

#[cfg(test)]
pub(crate) fn production_router_with_persistence_coordinator_for_test(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    clock: Arc<dyn Clock>,
    coordinator: Arc<dyn crate::features::monitoring::persistence::PersistenceCoordinator>,
) -> Router {
    production_router_from_state(
        production_state_with_persistence(config, db, keys, clock)
            .with_monitoring_persistence(coordinator),
    )
    .layer(axum::extract::connect_info::MockConnectInfo(
        "127.0.0.1:3010".parse::<std::net::SocketAddr>().unwrap(),
    ))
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

pub fn spawn_pricing_sync_scheduler(db: Arc<Database>, clock: Arc<dyn Clock>) {
    start_pricing_sync_scheduler(db, clock);
}

pub fn spawn_probe_background_tasks(db: Arc<Database>, clock: Arc<dyn Clock>) {
    let db_sweep = Arc::clone(&db);
    let now_secs = clock.now();
    tokio::spawn(async move {
        let _ = sweep_orphan_probe_keys(&db_sweep, now_secs).await;
    });
    if let Ok(outbound) = OutboundClient::new(Arc::new(crate::outbound::SystemDnsResolver)) {
        spawn_probe_reference_scheduler(
            Arc::new(ProbeReferenceCoordinator::default()),
            (*db).clone(),
            outbound,
            clock,
        );
    }
}

#[cfg(test)]
pub(crate) fn production_router_with_outbound_and_pricing_url(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    outbound: Arc<OutboundClient>,
    clock: Arc<dyn Clock>,
    catalog_url: String,
) -> Router {
    production_router_from_state(
        production_state_with_outbound(config, db, keys, outbound, clock)
            .with_pricing_catalog_url_for_test(catalog_url),
    )
}

#[cfg(test)]
pub(crate) fn production_router_with_outbound_and_limiter_for_test(
    config: Option<AuthConfig>,
    db: Option<Arc<Database>>,
    keys: Option<Arc<dyn ExternalKeyProvider>>,
    outbound: Arc<OutboundClient>,
    clock: Arc<dyn Clock>,
    key_limiter: Arc<dyn crate::features::keys::limiter::Limiter>,
) -> Router {
    production_router_from_state(
        crate::shared::http::production_state_with_outbound_and_limiter(
            config,
            db,
            keys,
            outbound,
            clock,
            key_limiter,
        ),
    )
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

#[cfg(test)]
#[path = "api_tests/mod.rs"]
mod tests;
