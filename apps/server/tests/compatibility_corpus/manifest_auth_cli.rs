use super::RouteDisposition;

pub(super) const ENTRIES: &[(&str, RouteDisposition, &str)] = &[
    (
        "/api/auth/login",
        RouteDisposition::NativeVerified,
        "Rust native PBKDF2+timingSafeEqual login with HttpOnly cookie + peer rate limit (T0.3/T0.9)",
    ),
    (
        "/api/auth/logout",
        RouteDisposition::NativeVerified,
        "Rust native CSRF+Origin logout clearing session cookie (T0.4)",
    ),
    (
        "/api/auth/oidc/callback",
        RouteDisposition::DeferredOutOfCore,
        "OIDC enterprise SSO deferred outside MVP core",
    ),
    (
        "/api/auth/oidc/start",
        RouteDisposition::DeferredOutOfCore,
        "OIDC enterprise SSO deferred outside MVP core",
    ),
    (
        "/api/auth/oidc/test",
        RouteDisposition::DeferredOutOfCore,
        "OIDC enterprise SSO deferred outside MVP core",
    ),
    (
        "/api/auth/password",
        RouteDisposition::NativeVerified,
        "Rust native session+CSRF+Origin password change with login limiter and session revocation (T3)",
    ),
    (
        "/api/auth/reset-password",
        RouteDisposition::IntentionalSecurityChange,
        "Removed unauthenticated/local-only password reset backdoor (T0.3/T0.9 fail-closed auth)",
    ),
    (
        "/api/auth/saml/acs",
        RouteDisposition::DeferredOutOfCore,
        "SAML enterprise SSO deferred outside MVP core",
    ),
    (
        "/api/auth/saml/metadata",
        RouteDisposition::DeferredOutOfCore,
        "SAML enterprise SSO deferred outside MVP core",
    ),
    (
        "/api/auth/saml/start",
        RouteDisposition::DeferredOutOfCore,
        "SAML enterprise SSO deferred outside MVP core",
    ),
    (
        "/api/auth/saml/test",
        RouteDisposition::DeferredOutOfCore,
        "SAML enterprise SSO deferred outside MVP core",
    ),
    (
        "/api/auth/status",
        RouteDisposition::IntentionalSecurityChange,
        "Replaced by authenticated GET /api/auth/session + GET /api/auth/csrf without leaking settings metadata (T0.4/T0.9)",
    ),
    (
        "/api/cli-tools/all-statuses",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI tool integration status deferred outside MVP core",
    ),
    (
        "/api/cli-tools/antigravity-mitm",
        RouteDisposition::IntentionalSecurityChange,
        "MITM sidecar & plaintext sudo password exposure eliminated; only mitmSudoConfigured boolean kept via /api/settings (T0.6/T0.9)",
    ),
    (
        "/api/cli-tools/antigravity-mitm/alias",
        RouteDisposition::IntentionalSecurityChange,
        "MITM sidecar local-only alias bypass removed; core aliases managed via authenticated /api/models/alias (T0.6/T0.10)",
    ),
    (
        "/api/cli-tools/claude-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/cline-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/codewhale-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/codex-profiles",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI profile integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/codex-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/copilot-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/cowork-mcp-registry",
        RouteDisposition::DeferredOutOfCore,
        "External MCP registry fetch deferred outside MVP core",
    ),
    (
        "/api/cli-tools/cowork-mcp-tools",
        RouteDisposition::DeferredOutOfCore,
        "External MCP tool invocation deferred outside MVP core",
    ),
    (
        "/api/cli-tools/cowork-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI settings integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/crush-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/deepseek-tui-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/devin-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/droid-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/forge-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/grok-build-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/hermes-profiles",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI profile integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/hermes-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/jcode-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/kilo-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/omp-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/openclaw-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/opencode-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/pi-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/cli-tools/smelt-settings",
        RouteDisposition::DeferredOutOfCore,
        "Host CLI file/process integration deferred outside MVP core",
    ),
    (
        "/api/combos",
        RouteDisposition::NativeVerified,
        "Rust native SQLite combo listing & creation with session+CSRF auth",
    ),
    (
        "/api/combos/[id]",
        RouteDisposition::NativeVerified,
        "Rust native SQLite GET/PUT/DELETE combo by id via /api/combos/{id}",
    ),
    (
        "/api/combos/presets",
        RouteDisposition::DeferredOutOfCore,
        "UI preset catalog deferred outside MVP core",
    ),
    (
        "/api/headroom/extras",
        RouteDisposition::DeferredOutOfCore,
        "Headroom sidecar proxy deferred outside MVP core",
    ),
    (
        "/api/headroom/proxy/[...path]",
        RouteDisposition::DeferredOutOfCore,
        "Headroom wildcard reverse proxy deferred outside MVP core (high SSRF/sidecar surface)",
    ),
    (
        "/api/headroom/restart",
        RouteDisposition::DeferredOutOfCore,
        "Headroom process lifecycle deferred outside MVP core",
    ),
    (
        "/api/headroom/start",
        RouteDisposition::DeferredOutOfCore,
        "Headroom process lifecycle deferred outside MVP core",
    ),
    (
        "/api/headroom/status",
        RouteDisposition::DeferredOutOfCore,
        "Headroom status deferred outside MVP core",
    ),
    (
        "/api/headroom/stop",
        RouteDisposition::DeferredOutOfCore,
        "Headroom process lifecycle deferred outside MVP core",
    ),
    (
        "/api/health",
        RouteDisposition::NativeVerified,
        "Rust native unauthenticated 204 No Content health probe",
    ),
    (
        "/api/init",
        RouteDisposition::IntentionalSecurityChange,
        "Replaced legacy Next.js initialization trigger with SvelteKit SPA + fail-closed /api/auth/session & /api/health (T0.9)",
    ),
    (
        "/api/keys",
        RouteDisposition::NativeVerified,
        "Rust native AES-GCM encrypted API key creation and metadata-only listing",
    ),
    (
        "/api/keys/[id]",
        RouteDisposition::NativeVerified,
        "Rust native metadata-only GET/PUT/DELETE /api/keys/{id} without exposing plaintext secret",
    ),
    (
        "/api/locale",
        RouteDisposition::DeferredOutOfCore,
        "Server locale cookie endpoint deferred to SvelteKit frontend UI",
    ),
];
