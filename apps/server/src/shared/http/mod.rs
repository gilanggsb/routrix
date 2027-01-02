//! Shared HTTP constants, error mapping, clocks, production state, JSON
//! extractors, re-auth gates, and legacy synthetic-auth fixture router.

pub(crate) mod clock;
pub(crate) mod extractors;
pub(crate) mod guards;
pub(crate) mod legacy_fixture;
pub(crate) mod live_usage;
pub(crate) mod model_caps;
pub(crate) mod monitoring;
pub(crate) mod monitoring_loop;
mod monitoring_metadata;
#[cfg(test)]
mod monitoring_metadata_tests;
#[cfg(test)]
mod monitoring_tests;
pub(crate) mod observability;
pub(crate) mod reauth;
pub(crate) mod sse;
pub(crate) mod state;
pub(crate) mod trusted_proxy;

use std::sync::atomic::{AtomicU64, Ordering};

use axum::{
    Json,
    http::StatusCode,
    response::{IntoResponse, Response},
};
use serde_json::json;

pub use clock::{Clock, ManualClock, SystemClock};
pub(crate) use clock::{
    format_epoch_utc, parse_epoch_utc, seconds_until_next_utc_day, seconds_until_next_utc_month,
};
pub(crate) use extractors::{
    gateway_body_bytes, gateway_request_json, headers_to_json, map_db_error, map_outbound_error,
    map_url_check_error, opt_json_non_empty_str, optional_request_json, req_json_str, request_json,
    request_json_limited, require_json,
};
pub(crate) use guards::{
    authenticate_production, authenticate_production_allowing_default, authenticate_v1_api_key,
    authorize_authenticated_mutation, authorize_mutation, clear_all_cookies_on_denied,
    clear_both_auth_cookies, clear_cookie_on_denied, cookie_headers, validate_origin,
};
#[cfg(feature = "e2e-fixture")]
pub use legacy_fixture::e2e_fixture_router;
pub(crate) use legacy_fixture::strict_alias_object;
pub use legacy_fixture::{AliasService, ChatCompletionsRequest, DashboardAuthVerifier, router};
#[cfg(test)]
pub(crate) use legacy_fixture::{ApiState, router_with_state};
pub(crate) use live_usage::{ActiveRequestGuard, UsageLiveTracker};
pub use monitoring::{MonitoringRequest, MonitoringTracker, RequestOutcome};
pub use observability::{
    ConsoleRequestId, REQUEST_ID_HEADER, RequestId, http_error_category, is_valid_request_id,
    with_http_observability,
};
pub(crate) use reauth::reauth_header_gate;
pub use reauth::{ReauthCredential, strict_reauth_credential};
#[cfg(test)]
pub(crate) use reauth::{verify_reauth_credential, verify_sensitive_reauth};
pub(crate) use sse::{SseBroadcast, SseEvent, sse_broadcast_response};
#[cfg(test)]
pub(crate) use state::production_state;
#[cfg(test)]
pub(crate) use state::production_state_with_outbound_and_limiter;
pub use state::resolve_auth_config_path;
pub(crate) use state::{
    ActivePrivacy, Authenticated, ProductionState, RefreshEntry, production_state_with_outbound,
    production_state_with_persistence, production_state_with_persistence_and_monitoring,
};
pub use trusted_proxy::TrustedProxies;

pub const DASHBOARD_AUTH_HEADER: &str = "x-routrix-dashboard-auth";
pub const CLI_TOKEN_HEADER: &str = "x-routrix-cli-token";
pub const REAUTH_PASSWORD_HEADER: &str = "x-routrix-reauth-password";
/// Backup passphrase for database export/import v2. The value is URL-encoded UTF-8.
pub const BACKUP_PASSPHRASE_HEADER: &str = "x-routrix-backup-passphrase";
pub(crate) const MAX_BODY_BYTES: usize = 64 * 1024;
/// Body limit for inference routes (`/v1/*` chat, messages, responses and the
/// dashboard chat). Coding agents such as Claude Code or Codex resend the whole
/// conversation, tool schemas and pasted images on every turn, so these bodies
/// are routinely far above the 64 KB management limit. The body is read only
/// after the API key or dashboard session has been checked. Matches nginx
/// `client_max_body_size 128m;`.
pub const MAX_GATEWAY_BODY_BYTES: usize = 128 * 1024 * 1024;
/// Enforced in the app: nginx allows 128m for all routes, so this is the real
/// import cap. Export compresses bundles with
/// gzip before encryption and refuses envelopes above this size.
pub(crate) const MAX_DATABASE_IMPORT_BYTES: usize = 32 * 1024 * 1024;
pub const MAX_LOGIN_BODY_BYTES: usize = 8 * 1024;
/// Concurrent password hash jobs. Each Argon2id hash uses about 19 MiB, so this
/// caps hashing memory near 76 MiB.
pub const PBKDF2_MAX_CONCURRENCY: usize = 4;
pub const LOGIN_FAILURE_THRESHOLD: u32 = 5;
pub const LOGIN_FAILURE_WINDOW_SECS: u64 = 60;
pub const LOGIN_LOCKOUT_SECS: u64 = 120;
pub(crate) const CSRF_HEADER: &str = "x-csrf-token";
pub(crate) const SEC_FETCH_SITE: &str = "sec-fetch-site";

static NEXT_REQUEST_DETAIL_ID: AtomicU64 = AtomicU64::new(1);

pub(crate) fn next_detail_id(prefix: &str, now_secs: u64) -> String {
    let seq = NEXT_REQUEST_DETAIL_ID.fetch_add(1, Ordering::Relaxed);
    format!("{prefix}-{now_secs}-{seq}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApiError {
    Unavailable,
    Denied,
    Forbidden,
    PasswordChangeRequired,
    ReauthRequired,
    InvalidInput,
    PassphraseRequired,
    PassphraseInvalid,
    TooLarge,
    BackupTooLarge,
    Limited,
    NotFound,
    BadGateway,
    HostNotFound,
    GatewayTimeout,
    Internal,
}

impl ApiError {
    pub fn status(self) -> StatusCode {
        match self {
            Self::Unavailable => StatusCode::SERVICE_UNAVAILABLE,
            Self::Denied => StatusCode::UNAUTHORIZED,
            Self::Forbidden | Self::PasswordChangeRequired | Self::ReauthRequired => {
                StatusCode::FORBIDDEN
            }
            Self::InvalidInput | Self::PassphraseRequired | Self::PassphraseInvalid => {
                StatusCode::BAD_REQUEST
            }
            Self::TooLarge | Self::BackupTooLarge => StatusCode::PAYLOAD_TOO_LARGE,
            Self::Limited => StatusCode::TOO_MANY_REQUESTS,
            Self::NotFound => StatusCode::NOT_FOUND,
            Self::BadGateway | Self::HostNotFound => StatusCode::BAD_GATEWAY,
            Self::GatewayTimeout => StatusCode::GATEWAY_TIMEOUT,
            Self::Internal => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }
}

impl ApiError {
    /// The fixed error text of the response body.
    pub fn message(self) -> &'static str {
        match self {
            Self::Unavailable => "dashboard auth unavailable",
            Self::Denied => "dashboard auth denied",
            Self::Forbidden => "model access denied",
            Self::PasswordChangeRequired => "password_change_required",
            Self::ReauthRequired => "reauth_required",
            Self::InvalidInput => "invalid request",
            Self::PassphraseRequired => "backup passphrase of at least 12 characters is required",
            Self::PassphraseInvalid => "backup passphrase is wrong or the backup is damaged",
            Self::TooLarge => "request too large",
            Self::BackupTooLarge => "backup exceeds the 32 MiB size limit",
            Self::Limited => "request limited",
            Self::NotFound => "alias not found",
            Self::BadGateway => "upstream request failed",
            Self::HostNotFound => "Could not find this host. Check the URL.",
            Self::GatewayTimeout => "upstream request timed out",
            Self::Internal => "internal server error",
        }
    }
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.status(), Json(json!({"error": self.message()}))).into_response()
    }
}
