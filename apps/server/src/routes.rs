//! Centralized route path constants for HTTP API and static dashboard handlers.

pub const HEALTH: &str = "/health";
pub const API_HEALTH: &str = "/api/health";
pub const SETTINGS_REQUIRE_LOGIN: &str = "/api/settings/require-login";

pub const AUTH_LOGIN: &str = "/api/auth/login";
pub const AUTH_SESSION: &str = "/api/auth/session";
pub const AUTH_REFRESH: &str = "/api/auth/refresh";
pub const AUTH_CSRF: &str = "/api/auth/csrf";
pub const AUTH_LOGOUT: &str = "/api/auth/logout";
pub const AUTH_PASSWORD: &str = "/api/auth/password";

pub const DASHBOARD_CHAT_COMPLETIONS: &str = "/api/dashboard/chat/completions";

pub const MODELS: &str = "/api/models";
pub const MODELS_ALIAS: &str = "/api/models/alias";
pub const MODELS_ALIAS_BULK_DELETE: &str = "/api/models/alias/bulk-delete";
pub const MODELS_ALIAS_BY_NAME: &str = "/api/models/alias/{alias}";

pub const SETTINGS: &str = "/api/settings";
pub const SETTINGS_DATABASE: &str = "/api/settings/database";
pub const SYSTEM_RESTART: &str = "/api/system/restart";
pub const SYSTEM_VERSION: &str = "/api/system/version";
pub const SYSTEM_UPDATE: &str = "/api/system/update";
pub const SYSTEM_UPDATE_CHECK: &str = "/api/system/update/check";

pub const PRIVACY_SCAN: &str = "/api/privacy/scan";
pub const PRIVACY_FINDINGS: &str = "/api/privacy/findings";
pub const PRIVACY_RULES: &str = "/api/privacy/rules";

pub const PROVIDERS: &str = "/api/providers";
pub const PROVIDER_BY_ID: &str = "/api/providers/{id}";
pub const PROVIDER_MODELS_BY_ID: &str = "/api/providers/{id}/models";
pub const PROVIDERS_VALIDATE: &str = "/api/providers/validate";

pub const PROVIDER_PREFIX_BY_ID: &str = "/api/provider-prefix/{id}";

pub const PROVIDER_ENV: &str = "/api/provider-env";
pub const PROVIDER_ENV_BY_NAME: &str = "/api/provider-env/{name}";

pub const PROVIDER_NODES: &str = "/api/provider-nodes";
pub const PROVIDER_NODE_BY_ID: &str = "/api/provider-nodes/{id}";
pub const PROVIDER_NODES_VALIDATE: &str = "/api/provider-nodes/validate";

pub const PROXY_POOLS: &str = "/api/proxy-pools";
pub const PROXY_POOL_BY_ID: &str = "/api/proxy-pools/{id}";
pub const PROXY_POOL_TEST: &str = "/api/proxy-pools/{id}/test";

pub const PRICING: &str = "/api/pricing";
pub const PRICING_SYNC: &str = "/api/pricing/sync";

pub const PROBE_CUSTOM_MODELS: &str = "/api/probe/custom/models";
pub const PROBE_RUNS: &str = "/api/probe/runs";
pub const PROBE_RUN_BY_ID: &str = "/api/probe/runs/{id}";
pub const PROBE_RUN_SAMPLE_BY_INDEX: &str = "/api/probe/runs/{id}/samples/{index}";
pub const PROBE_HISTORY: &str = "/api/probe/history";
pub const PROBE_REFERENCE: &str = "/api/probe/reference";
pub const PROBE_REFERENCE_REFRESH: &str = "/api/probe/reference/refresh";
pub const PROBE_LIBRARY: &str = "/api/probe/library";

pub const USAGE: &str = "/api/usage";
pub const USAGE_STATS: &str = "/api/usage/stats";
pub const USAGE_STREAM: &str = "/api/usage/stream";
pub const MONITORING_STREAM: &str = "/api/monitoring/stream";
pub const MONITORING_HISTORY: &str = "/api/monitoring/history";
pub const USAGE_HISTORY: &str = "/api/usage/history";
pub const USAGE_BREAKDOWN: &str = "/api/usage/breakdown";
pub const USAGE_REQUEST_DETAILS: &str = "/api/usage/request-details";
pub const USAGE_REQUEST_DETAILS_OPTIONS: &str = "/api/usage/request-details/options";

pub const CONSOLE_LOGS: &str = "/api/console-logs";
pub const CONSOLE_LOGS_STREAM: &str = "/api/console-logs/stream";

pub const COMBOS: &str = "/api/combos";
pub const COMBO_BY_ID: &str = "/api/combos/{id}";

pub const API_KEYS: &str = "/api/api-keys";
pub const KEYS: &str = "/api/keys";
pub const KEY_BY_ID: &str = "/api/keys/{id}";

pub const V1_ROOT: &str = "/v1";
pub const API_V1_ROOT: &str = "/api/v1";
pub const V1_CHAT_COMPLETIONS: &str = "/v1/chat/completions";
pub const API_V1_CHAT_COMPLETIONS: &str = "/api/v1/chat/completions";
pub const V1_MESSAGES: &str = "/v1/messages";
pub const API_V1_MESSAGES: &str = "/api/v1/messages";
pub const V1_MESSAGES_COUNT_TOKENS: &str = "/v1/messages/count_tokens";
pub const API_V1_MESSAGES_COUNT_TOKENS: &str = "/api/v1/messages/count_tokens";
pub const V1_RESPONSES: &str = "/v1/responses";
pub const API_V1_RESPONSES: &str = "/api/v1/responses";
pub const V1_RESPONSES_COMPACT: &str = "/v1/responses/compact";
pub const API_V1_RESPONSES_COMPACT: &str = "/api/v1/responses/compact";
pub const V1_MODELS: &str = "/v1/models";
pub const API_V1_MODELS: &str = "/api/v1/models";
pub const V1_MODELS_INFO: &str = "/v1/models/info";
pub const API_V1_MODELS_INFO: &str = "/api/v1/models/info";
pub const V1BETA_MODELS: &str = "/v1beta/models";
pub const API_V1BETA_MODELS: &str = "/api/v1beta/models";
pub const V1_WEB_FETCH: &str = "/v1/web/fetch";
pub const API_V1_WEB_FETCH: &str = "/api/v1/web/fetch";

pub const V1_ADVERTISED_ENDPOINTS: &[&str] = &[
    V1_CHAT_COMPLETIONS,
    V1_MESSAGES,
    V1_MESSAGES_COUNT_TOKENS,
    V1_RESPONSES,
    V1_RESPONSES_COMPACT,
    V1_MODELS,
    V1_MODELS_INFO,
    V1BETA_MODELS,
    V1_WEB_FETCH,
];

pub const DASHBOARD_HTML_ROUTES: &[(&str, &str)] = &[
    ("/dashboard", "dashboard.html"),
    ("/dashboard/chat", "dashboard/chat.html"),
    ("/dashboard/playground", "dashboard/playground.html"),
    ("/dashboard/login", "dashboard/login.html"),
    ("/dashboard/fixture", "dashboard/fixture.html"),
    ("/dashboard/providers", "dashboard/providers.html"),
    ("/dashboard/probe", "dashboard/probe.html"),
    ("/dashboard/keys", "dashboard/keys.html"),
    ("/dashboard/models", "dashboard/models.html"),
    ("/dashboard/proxy-pools", "dashboard/proxy-pools.html"),
    ("/dashboard/usage", "dashboard/usage.html"),
    (
        "/dashboard/live-monitoring",
        "dashboard/live-monitoring.html",
    ),
    ("/dashboard/console-log", "dashboard/console-log.html"),
    ("/dashboard/privacy", "dashboard/privacy.html"),
    ("/dashboard/settings", "dashboard/settings.html"),
];

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn centralized_route_tables_have_unique_leading_slash_paths() {
        let mut html_paths = HashSet::new();
        for (path, file) in DASHBOARD_HTML_ROUTES {
            assert!(path.starts_with('/'));
            assert!(file.ends_with(".html"));
            assert!(html_paths.insert(*path), "duplicate html route {path}");
        }

        let mut v1_paths = HashSet::new();
        for path in V1_ADVERTISED_ENDPOINTS {
            assert!(path.starts_with("/v1"));
            assert!(v1_paths.insert(*path), "duplicate v1 endpoint {path}");
        }
    }
}
