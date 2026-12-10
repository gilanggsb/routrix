use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
};

use axum::{
    Router,
    body::{Body, to_bytes},
    extract::connect_info::MockConnectInfo,
    http::{HeaderValue, Method, Request, StatusCode, header},
    response::Response,
};
use ring::rand::SystemRandom;
use serde_json::{Value, json};
use server::{
    api::{ManualClock, REAUTH_PASSWORD_HEADER, production_router_with_outbound},
    auth::{AuthConfig, CookieTransport, MIN_PBKDF2_ITERATIONS, MIN_SESSION_LIFETIME_SECS},
    db::{Database, UsageRecordInput},
    keys::{ExternalKeyProvider, InMemoryKeyProvider},
    outbound::{OutboundClient, StaticDnsResolver},
};
use tower::ServiceExt;

const APPENDIX_MD: &str = include_str!("../../../audit/API_ROUTE_APPENDIX.md");
const MATRIX_MD: &str = include_str!("../../../.grimoire/evidence/P5-176-route-cutover-matrix.md");
const ORIGIN_VALUE: &str = "http://localhost:20127";
const PASSWORD: &str = "p5-corpus-password";
const CLI_TOKEN: &str = "p5-corpus-cli-token";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RouteDisposition {
    NativeVerified,
    IntentionalSecurityChange,
    DeferredOutOfCore,
}

const ROUTE_DISPOSITIONS: &[(&str, RouteDisposition, &str)] = &[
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
    (
        "/api/mcp/[plugin]/message",
        RouteDisposition::DeferredOutOfCore,
        "MCP host plugin bridge deferred outside MVP core",
    ),
    (
        "/api/mcp/[plugin]/sse",
        RouteDisposition::DeferredOutOfCore,
        "MCP host plugin SSE bridge deferred outside MVP core",
    ),
    (
        "/api/media-providers/tts/deepgram/voices",
        RouteDisposition::DeferredOutOfCore,
        "Media TTS voice discovery deferred outside MVP core",
    ),
    (
        "/api/media-providers/tts/elevenlabs/models",
        RouteDisposition::DeferredOutOfCore,
        "Media TTS model discovery deferred outside MVP core",
    ),
    (
        "/api/media-providers/tts/elevenlabs/voices",
        RouteDisposition::DeferredOutOfCore,
        "Media TTS voice discovery deferred outside MVP core",
    ),
    (
        "/api/media-providers/tts/inworld/voices",
        RouteDisposition::DeferredOutOfCore,
        "Media TTS voice discovery deferred outside MVP core",
    ),
    (
        "/api/media-providers/tts/minimax/voices",
        RouteDisposition::DeferredOutOfCore,
        "Media TTS voice discovery deferred outside MVP core",
    ),
    (
        "/api/media-providers/tts/voices",
        RouteDisposition::DeferredOutOfCore,
        "Media TTS voice catalog deferred outside MVP core",
    ),
    (
        "/api/models",
        RouteDisposition::NativeVerified,
        "Rust native GET/PUT /api/models fixing T0.10 (alias, model) argument order with fail-closed auth+CSRF",
    ),
    (
        "/api/models/alias",
        RouteDisposition::NativeVerified,
        "Rust native PUT/GET/DELETE model alias persistence via SQLite kv scope model_aliases",
    ),
    (
        "/api/models/availability",
        RouteDisposition::DeferredOutOfCore,
        "Cooldown/availability management UI helper deferred outside MVP core",
    ),
    (
        "/api/models/catalog-sync",
        RouteDisposition::DeferredOutOfCore,
        "Remote model catalog sync deferred outside MVP core",
    ),
    (
        "/api/models/custom",
        RouteDisposition::DeferredOutOfCore,
        "Custom model registry CRUD deferred outside MVP core",
    ),
    (
        "/api/models/disabled",
        RouteDisposition::DeferredOutOfCore,
        "Disabled models list deferred outside MVP core",
    ),
    (
        "/api/models/test",
        RouteDisposition::DeferredOutOfCore,
        "Interactive model probe deferred outside MVP core",
    ),
    (
        "/api/oauth/[provider]/[action]",
        RouteDisposition::DeferredOutOfCore,
        "Interactive provider OAuth browser flow deferred outside MVP core",
    ),
    (
        "/api/oauth/codex/bulk-import",
        RouteDisposition::DeferredOutOfCore,
        "CLI credential import flow deferred outside MVP core",
    ),
    (
        "/api/oauth/codex/import-token",
        RouteDisposition::DeferredOutOfCore,
        "CLI credential import flow deferred outside MVP core",
    ),
    (
        "/api/oauth/commandcode/auto-import",
        RouteDisposition::DeferredOutOfCore,
        "Local filesystem auto-import deferred outside MVP core",
    ),
    (
        "/api/oauth/cursor/auto-import",
        RouteDisposition::DeferredOutOfCore,
        "Local filesystem/process auto-import deferred outside MVP core",
    ),
    (
        "/api/oauth/cursor/import",
        RouteDisposition::DeferredOutOfCore,
        "CLI credential import flow deferred outside MVP core",
    ),
    (
        "/api/oauth/gitlab/pat",
        RouteDisposition::DeferredOutOfCore,
        "GitLab PAT exchange deferred outside MVP core",
    ),
    (
        "/api/oauth/grok-cli/bulk-import",
        RouteDisposition::DeferredOutOfCore,
        "CLI credential import flow deferred outside MVP core",
    ),
    (
        "/api/oauth/iflow/cookie",
        RouteDisposition::DeferredOutOfCore,
        "Cookie token import flow deferred outside MVP core",
    ),
    (
        "/api/oauth/kiro/api-key",
        RouteDisposition::DeferredOutOfCore,
        "Kiro token import flow deferred outside MVP core",
    ),
    (
        "/api/oauth/kiro/auto-import",
        RouteDisposition::DeferredOutOfCore,
        "Local filesystem auto-import deferred outside MVP core",
    ),
    (
        "/api/oauth/kiro/import",
        RouteDisposition::DeferredOutOfCore,
        "Kiro token import flow deferred outside MVP core",
    ),
    (
        "/api/oauth/kiro/import-cli-proxy",
        RouteDisposition::DeferredOutOfCore,
        "Kiro CLI proxy import deferred outside MVP core",
    ),
    (
        "/api/oauth/kiro/social-authorize",
        RouteDisposition::DeferredOutOfCore,
        "Kiro browser authorize deferred outside MVP core",
    ),
    (
        "/api/oauth/kiro/social-exchange",
        RouteDisposition::DeferredOutOfCore,
        "Kiro browser exchange deferred outside MVP core",
    ),
    (
        "/api/oauth/xiaomi-mimo/api-key",
        RouteDisposition::DeferredOutOfCore,
        "Xiaomi MiMo key import deferred outside MVP core",
    ),
    (
        "/api/oauth/xiaomi-mimo/auto-import",
        RouteDisposition::DeferredOutOfCore,
        "Local filesystem auto-import deferred outside MVP core",
    ),
    (
        "/api/oauth/xiaomi-mimo/login/start",
        RouteDisposition::DeferredOutOfCore,
        "Browser login poll deferred outside MVP core",
    ),
    (
        "/api/oauth/xiaomi-mimo/login/status",
        RouteDisposition::DeferredOutOfCore,
        "Browser login status poll deferred outside MVP core",
    ),
    (
        "/api/oauth/zed/auto-import",
        RouteDisposition::DeferredOutOfCore,
        "Local filesystem auto-import deferred outside MVP core",
    ),
    (
        "/api/oauth/zed/import",
        RouteDisposition::DeferredOutOfCore,
        "Zed credential import deferred outside MVP core",
    ),
    (
        "/api/pricing",
        RouteDisposition::NativeVerified,
        "Rust native GET/PATCH/DELETE /api/pricing rate table & overrides (P11)",
    ),
    (
        "/api/provider-nodes",
        RouteDisposition::NativeVerified,
        "Rust native GET/POST provider-nodes with save-boundary SSRF guard (P3)",
    ),
    (
        "/api/provider-nodes/[id]",
        RouteDisposition::NativeVerified,
        "Rust native PUT/DELETE provider-nodes/{id} with SSRF guard (P5)",
    ),
    (
        "/api/provider-nodes/validate",
        RouteDisposition::NativeVerified,
        "Rust native session+CSRF+OutboundClient SSRF-guarded node validator (P3)",
    ),
    (
        "/api/providers",
        RouteDisposition::NativeVerified,
        "Rust native AES-GCM encrypted POST + redacted GET provider connections (P5)",
    ),
    (
        "/api/providers/[id]",
        RouteDisposition::NativeVerified,
        "Rust native redacted GET/PUT/DELETE provider connection by id (P5)",
    ),
    (
        "/api/providers/[id]/models",
        RouteDisposition::DeferredOutOfCore,
        "Upstream per-connection model discovery deferred outside MVP core",
    ),
    (
        "/api/providers/[id]/overrides",
        RouteDisposition::DeferredOutOfCore,
        "Per-provider header/model override map deferred outside MVP core",
    ),
    (
        "/api/providers/[id]/test",
        RouteDisposition::DeferredOutOfCore,
        "Stored-connection probe deferred; validate endpoint covers SSRF-guarded check",
    ),
    (
        "/api/providers/[id]/test-models",
        RouteDisposition::DeferredOutOfCore,
        "Per-model batch test deferred outside MVP core",
    ),
    (
        "/api/providers/client",
        RouteDisposition::DeferredOutOfCore,
        "Frontend client helper metadata deferred outside MVP core",
    ),
    (
        "/api/providers/kilo/free-models",
        RouteDisposition::DeferredOutOfCore,
        "Third-party Kilo catalog proxy deferred outside MVP core",
    ),
    (
        "/api/providers/suggested-models",
        RouteDisposition::DeferredOutOfCore,
        "Upstream model suggestion proxy deferred outside MVP core",
    ),
    (
        "/api/providers/test-batch",
        RouteDisposition::DeferredOutOfCore,
        "Batch provider test deferred outside MVP core",
    ),
    (
        "/api/providers/validate",
        RouteDisposition::NativeVerified,
        "Rust native session+CSRF+OutboundClient SSRF-guarded provider validator (P3)",
    ),
    (
        "/api/providers/web-login",
        RouteDisposition::DeferredOutOfCore,
        "Interactive browser web-login flow deferred outside MVP core",
    ),
    (
        "/api/proxy-pools",
        RouteDisposition::NativeVerified,
        "Rust native GET/POST proxy-pools with SSRF URL validation and secret redaction (P5)",
    ),
    (
        "/api/proxy-pools/[id]",
        RouteDisposition::NativeVerified,
        "Rust native GET/PUT/DELETE proxy-pools/{id} with SSRF validation (P5)",
    ),
    (
        "/api/proxy-pools/[id]/test",
        RouteDisposition::NativeVerified,
        "Rust native POST /api/proxy-pools/{id}/test SSRF-guarded probe persisting testStatus (P11)",
    ),
    (
        "/api/proxy-pools/cloudflare-deploy",
        RouteDisposition::DeferredOutOfCore,
        "External SaaS worker deployment deferred outside MVP core",
    ),
    (
        "/api/proxy-pools/deno-deploy",
        RouteDisposition::DeferredOutOfCore,
        "External SaaS worker deployment deferred outside MVP core",
    ),
    (
        "/api/proxy-pools/netlify-deploy",
        RouteDisposition::DeferredOutOfCore,
        "External SaaS function deployment deferred outside MVP core",
    ),
    (
        "/api/proxy-pools/vercel-deploy",
        RouteDisposition::DeferredOutOfCore,
        "External SaaS function deployment deferred outside MVP core",
    ),
    (
        "/api/pxpipe/health",
        RouteDisposition::DeferredOutOfCore,
        "Pxpipe sidecar binary management deferred outside MVP core",
    ),
    (
        "/api/pxpipe/install",
        RouteDisposition::DeferredOutOfCore,
        "Pxpipe sidecar binary management deferred outside MVP core",
    ),
    (
        "/api/pxpipe/logs",
        RouteDisposition::DeferredOutOfCore,
        "Pxpipe sidecar binary logs deferred outside MVP core",
    ),
    (
        "/api/pxpipe/restart",
        RouteDisposition::DeferredOutOfCore,
        "Pxpipe sidecar process control deferred outside MVP core",
    ),
    (
        "/api/pxpipe/start",
        RouteDisposition::DeferredOutOfCore,
        "Pxpipe sidecar process control deferred outside MVP core",
    ),
    (
        "/api/pxpipe/stats",
        RouteDisposition::DeferredOutOfCore,
        "Pxpipe sidecar stats deferred outside MVP core",
    ),
    (
        "/api/pxpipe/status",
        RouteDisposition::DeferredOutOfCore,
        "Pxpipe sidecar status deferred outside MVP core",
    ),
    (
        "/api/pxpipe/stop",
        RouteDisposition::DeferredOutOfCore,
        "Pxpipe sidecar process control deferred outside MVP core",
    ),
    (
        "/api/settings",
        RouteDisposition::NativeVerified,
        "Rust native settings GET/PATCH with mitmSudoConfigured redaction (T0.6)",
    ),
    (
        "/api/settings/database",
        RouteDisposition::NativeVerified,
        "Rust native strict re-auth + CSRF database export & atomic rollback import (P2)",
    ),
    (
        "/api/settings/proxy-test",
        RouteDisposition::IntentionalSecurityChange,
        "Replaced arbitrary proxy probe with strict session+CSRF SSRF-pinned /api/provider-nodes/validate and /api/providers/validate (T0.7)",
    ),
    (
        "/api/settings/require-login",
        RouteDisposition::NativeVerified,
        "Rust native fail-closed endpoint reporting requireLogin=true (T0.9)",
    ),
    (
        "/api/shutdown",
        RouteDisposition::IntentionalSecurityChange,
        "Disabled HTTP-triggered server process shutdown endpoint from web API (T0.9 OS lifecycle separation)",
    ),
    (
        "/api/tags",
        RouteDisposition::DeferredOutOfCore,
        "Ollama-compatible model tags endpoint deferred outside MVP core",
    ),
    (
        "/api/translator/console-logs",
        RouteDisposition::DeferredOutOfCore,
        "Dashboard translator playground logs deferred outside MVP core",
    ),
    (
        "/api/translator/console-logs/stream",
        RouteDisposition::DeferredOutOfCore,
        "Dashboard translator playground SSE deferred outside MVP core",
    ),
    (
        "/api/translator/load",
        RouteDisposition::DeferredOutOfCore,
        "Dashboard translator playground loader deferred outside MVP core",
    ),
    (
        "/api/translator/save",
        RouteDisposition::DeferredOutOfCore,
        "Dashboard translator playground saver deferred outside MVP core",
    ),
    (
        "/api/translator/send",
        RouteDisposition::DeferredOutOfCore,
        "Dashboard translator playground live send deferred outside MVP core",
    ),
    (
        "/api/translator/translate",
        RouteDisposition::DeferredOutOfCore,
        "Dashboard translator playground preview deferred outside MVP core",
    ),
    (
        "/api/tunnel/disable",
        RouteDisposition::DeferredOutOfCore,
        "External tunnel lifecycle deferred outside MVP core",
    ),
    (
        "/api/tunnel/enable",
        RouteDisposition::DeferredOutOfCore,
        "External tunnel lifecycle deferred outside MVP core",
    ),
    (
        "/api/tunnel/status",
        RouteDisposition::DeferredOutOfCore,
        "External tunnel status deferred outside MVP core",
    ),
    (
        "/api/tunnel/tailscale-check",
        RouteDisposition::DeferredOutOfCore,
        "Host Tailscale binary inspection deferred outside MVP core",
    ),
    (
        "/api/tunnel/tailscale-disable",
        RouteDisposition::DeferredOutOfCore,
        "Host Tailscale lifecycle deferred outside MVP core",
    ),
    (
        "/api/tunnel/tailscale-enable",
        RouteDisposition::DeferredOutOfCore,
        "Host Tailscale lifecycle deferred outside MVP core",
    ),
    (
        "/api/tunnel/tailscale-install",
        RouteDisposition::DeferredOutOfCore,
        "Host Tailscale installer deferred outside MVP core",
    ),
    (
        "/api/usage/[connectionId]",
        RouteDisposition::DeferredOutOfCore,
        "Provider-specific quota query deferred outside MVP core",
    ),
    (
        "/api/usage/[connectionId]/claude-reset",
        RouteDisposition::DeferredOutOfCore,
        "Claude quota reset helper deferred outside MVP core",
    ),
    (
        "/api/usage/[connectionId]/codex-reset-credits",
        RouteDisposition::DeferredOutOfCore,
        "Codex credit reset helper deferred outside MVP core",
    ),
    (
        "/api/usage/chart",
        RouteDisposition::DeferredOutOfCore,
        "Aggregated chart buckets deferred; core summary served at /api/usage",
    ),
    (
        "/api/usage/history",
        RouteDisposition::NativeVerified,
        "Rust native session-authenticated SQLite usageHistory list endpoint",
    ),
    (
        "/api/usage/logs",
        RouteDisposition::DeferredOutOfCore,
        "Log file viewer endpoint deferred outside MVP core",
    ),
    (
        "/api/usage/providers",
        RouteDisposition::DeferredOutOfCore,
        "Per-provider rollup breakdown deferred outside MVP core",
    ),
    (
        "/api/usage/request-details",
        RouteDisposition::NativeVerified,
        "Rust native session-authenticated requestDetails list with recursive header/secret redaction",
    ),
    (
        "/api/usage/request-logs",
        RouteDisposition::DeferredOutOfCore,
        "Raw flat request-logs tail deferred outside MVP core",
    ),
    (
        "/api/usage/stats",
        RouteDisposition::NativeVerified,
        "Rust native session-authenticated usage summary stats & daily rollup",
    ),
    (
        "/api/usage/stream",
        RouteDisposition::DeferredOutOfCore,
        "Live usage SSE tail deferred outside MVP core",
    ),
    (
        "/api/v1",
        RouteDisposition::NativeVerified,
        "Rust native API-key-authenticated gateway capability index (/v1 & /api/v1)",
    ),
    (
        "/api/v1/api/chat",
        RouteDisposition::DeferredOutOfCore,
        "Legacy duplicate /api/v1/api/chat alias replaced by canonical /v1/chat/completions",
    ),
    (
        "/api/v1/audio/speech",
        RouteDisposition::DeferredOutOfCore,
        "Text-to-speech modality deferred outside text/tool-calling MVP core",
    ),
    (
        "/api/v1/audio/transcriptions",
        RouteDisposition::DeferredOutOfCore,
        "Speech-to-text multipart modality deferred outside MVP core",
    ),
    (
        "/api/v1/audio/voices",
        RouteDisposition::DeferredOutOfCore,
        "Audio voice discovery deferred outside MVP core",
    ),
    (
        "/api/v1/chat/completions",
        RouteDisposition::NativeVerified,
        "Rust native OpenAI Chat Completions translator, streaming SSE, fallback & usage metering",
    ),
    (
        "/api/v1/embeddings",
        RouteDisposition::DeferredOutOfCore,
        "Embeddings modality deferred outside chat/messages/responses MVP core",
    ),
    (
        "/api/v1/images/generations",
        RouteDisposition::DeferredOutOfCore,
        "Image generation modality deferred outside MVP core",
    ),
    (
        "/api/v1/messages",
        RouteDisposition::NativeVerified,
        "Rust native Claude Messages translator, SSE framing & cross-protocol fallback",
    ),
    (
        "/api/v1/messages/count_tokens",
        RouteDisposition::NativeVerified,
        "Rust native API-key-authenticated ceil(chars/4) token counter with invalid-JSON 400",
    ),
    (
        "/api/v1/models",
        RouteDisposition::NativeVerified,
        "Rust native API-key-authenticated model catalog filtered by accessAllow",
    ),
    (
        "/api/v1/models/[...model]",
        RouteDisposition::DeferredOutOfCore,
        "Wildcard single-model metadata route deferred; list served at /v1/models/info",
    ),
    (
        "/api/v1/models/info",
        RouteDisposition::NativeVerified,
        "Rust native API-key-authenticated model info list filtered by accessAllow",
    ),
    (
        "/api/v1/responses",
        RouteDisposition::NativeVerified,
        "Rust native OpenAI Responses API translator, SSE framing & forced-SSE JSON aggregation",
    ),
    (
        "/api/v1/responses/compact",
        RouteDisposition::NativeVerified,
        "Rust native non-streaming Responses compact gateway dispatch with API-key auth",
    ),
    (
        "/api/v1/search",
        RouteDisposition::DeferredOutOfCore,
        "External web search adapter deferred outside MVP core",
    ),
    (
        "/api/v1/systemone",
        RouteDisposition::DeferredOutOfCore,
        "System One routing judge endpoint deferred outside MVP core",
    ),
    (
        "/api/v1/videos/[id]",
        RouteDisposition::DeferredOutOfCore,
        "Video generation job polling deferred outside MVP core",
    ),
    (
        "/api/v1/videos/edits",
        RouteDisposition::DeferredOutOfCore,
        "Video editing modality deferred outside MVP core",
    ),
    (
        "/api/v1/videos/extensions",
        RouteDisposition::DeferredOutOfCore,
        "Video extension modality deferred outside MVP core",
    ),
    (
        "/api/v1/videos/generations",
        RouteDisposition::DeferredOutOfCore,
        "Video generation modality deferred outside MVP core",
    ),
    (
        "/api/v1/web/fetch",
        RouteDisposition::NativeVerified,
        "Rust native API-key-authenticated OutboundClient SSRF-guarded fetch (/v1/web/fetch & /api/v1/web/fetch)",
    ),
    (
        "/api/v1beta/models",
        RouteDisposition::NativeVerified,
        "Rust native API-key-authenticated Gemini-format model catalog filtered by accessAllow",
    ),
    (
        "/api/v1beta/models/[...path]",
        RouteDisposition::DeferredOutOfCore,
        "Gemini streaming/action pass-through deferred pending full Gemini translator integration",
    ),
    (
        "/api/version",
        RouteDisposition::DeferredOutOfCore,
        "NPM package version metadata endpoint deferred outside MVP core",
    ),
    (
        "/api/version/shutdown",
        RouteDisposition::IntentionalSecurityChange,
        "Disabled HTTP-triggered server shutdown from version endpoint (T0.9)",
    ),
    (
        "/api/version/update",
        RouteDisposition::IntentionalSecurityChange,
        "Disabled HTTP-triggered self-update execution from web API (T0.9 OS lifecycle boundary)",
    ),
];

fn parse_appendix_routes(md: &str) -> Vec<String> {
    let mut rows = Vec::new();
    for line in md.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with("| /api/") {
            continue;
        }
        let cols: Vec<&str> = trimmed.split('|').map(str::trim).collect();
        if cols.len() >= 6 {
            rows.push(cols[1].to_owned());
        }
    }
    rows
}

fn unique_dir(name: &str) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let dir = fs::canonicalize(std::env::temp_dir())
        .unwrap()
        .join(format!(
            "routrix-p5-corpus-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
    let _ = fs::remove_dir_all(&dir);
    dir
}

fn test_auth_config(root: &Path) -> AuthConfig {
    let path = root.join("auth.json");
    AuthConfig::provision(
        &path,
        PASSWORD.as_bytes(),
        CLI_TOKEN.as_bytes(),
        CookieTransport::LoopbackHttp,
        ORIGIN_VALUE,
        MIN_PBKDF2_ITERATIONS,
        MIN_SESSION_LIFETIME_SECS,
        &SystemRandom::new(),
    )
    .unwrap();
    AuthConfig::load(&path).unwrap()
}

fn cookie_from(resp: &Response) -> String {
    resp.headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .split(';')
        .next()
        .unwrap()
        .to_owned()
}

async fn response_json(resp: Response) -> Value {
    let bytes = to_bytes(resp.into_body(), 1024 * 1024).await.unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

fn session_json_req(
    method: Method,
    uri: &str,
    cookie: &str,
    csrf: &str,
    body: Value,
) -> Request<Body> {
    Request::builder()
        .method(method)
        .uri(uri)
        .header(header::CONTENT_TYPE, "application/json")
        .header(header::ORIGIN, ORIGIN_VALUE)
        .header("sec-fetch-site", "same-origin")
        .header(header::COOKIE, cookie)
        .header("x-csrf-token", csrf)
        .body(Body::from(serde_json::to_vec(&body).unwrap()))
        .unwrap()
}

#[test]
fn compatibility_corpus_covers_all_176_routes_without_omissions() {
    let appendix = parse_appendix_routes(APPENDIX_MD);
    assert_eq!(appendix.len(), 176, "expected 176 routes in appendix");

    let appendix_set: BTreeSet<&str> = appendix.iter().map(String::as_str).collect();
    assert_eq!(appendix_set.len(), 176, "appendix contains duplicate paths");

    let mut manifest_map = BTreeMap::new();
    for (route, disposition, rationale) in ROUTE_DISPOSITIONS {
        assert!(!rationale.trim().is_empty(), "empty rationale for {route}");
        let prev = manifest_map.insert(*route, (*disposition, *rationale));
        assert!(prev.is_none(), "duplicate route in manifest: {route}");
    }

    let manifest_set: BTreeSet<&str> = manifest_map.keys().copied().collect();
    let missing: Vec<&&str> = appendix_set.difference(&manifest_set).collect();
    let extra: Vec<&&str> = manifest_set.difference(&appendix_set).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "176-route corpus drift detected: missing={missing:?}, extra={extra:?}"
    );
    assert_eq!(manifest_map.len(), 176);

    let native_count = manifest_map
        .values()
        .filter(|(d, _)| *d == RouteDisposition::NativeVerified)
        .count();
    let changed_count = manifest_map
        .values()
        .filter(|(d, _)| *d == RouteDisposition::IntentionalSecurityChange)
        .count();
    let deferred_count = manifest_map
        .values()
        .filter(|(d, _)| *d == RouteDisposition::DeferredOutOfCore)
        .count();
    assert_eq!(native_count + changed_count + deferred_count, 176);
    assert_eq!(native_count, 35);
    assert_eq!(changed_count, 9);
    assert_eq!(deferred_count, 132);

    let mut matrix_map = BTreeMap::new();
    for line in MATRIX_MD.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('|') {
            continue;
        }
        let cols: Vec<&str> = trimmed.split('|').map(str::trim).collect();
        if cols.len() >= 6 && cols[1].parse::<usize>().is_ok() && cols[2].starts_with("/api/") {
            let disp = match cols[4] {
                "`NATIVE_VERIFIED`" => RouteDisposition::NativeVerified,
                "`INTENTIONAL_SECURITY_CHANGE`" => RouteDisposition::IntentionalSecurityChange,
                "`DEFERRED_OUT_OF_CORE`" => RouteDisposition::DeferredOutOfCore,
                other => panic!("unexpected disposition in matrix for {}: {other}", cols[2]),
            };
            assert!(
                matrix_map.insert(cols[2], disp).is_none(),
                "duplicate route in matrix: {}",
                cols[2]
            );
        }
    }
    assert_eq!(
        matrix_map.len(),
        176,
        "matrix must cover all 176 historical routes"
    );
    for (route, (expected, _)) in &manifest_map {
        assert_eq!(
            matrix_map.get(route),
            Some(expected),
            "matrix mismatch for route {route}"
        );
    }
}

#[tokio::test]
async fn compatibility_corpus_enforces_all_native_contracts() {
    let root = unique_dir("contracts");
    fs::create_dir_all(&root).unwrap();
    let db = Arc::new(Database::open(&root).await.unwrap());
    db.migrate().await.unwrap();
    let keys: Arc<dyn ExternalKeyProvider> =
        Arc::new(InMemoryKeyProvider::single(1, [0x51u8; 32]).unwrap());
    let config = test_auth_config(&root);
    let clock = Arc::new(ManualClock::new(1_765_340_000));
    let dns = Arc::new(StaticDnsResolver::new(vec![(
        "api.example.test".to_owned(),
        vec![IpAddr::V4(Ipv4Addr::new(93, 184, 216, 34))],
    )]));
    let outbound = Arc::new(OutboundClient::new(dns).unwrap());

    let router: Router = production_router_with_outbound(
        Some(config),
        Some(db.clone()),
        Some(keys.clone()),
        outbound,
        clock,
    )
    .layer(MockConnectInfo(
        "127.0.0.1:4410".parse::<SocketAddr>().unwrap(),
    ));

    // 1. Health & fail-closed requireLogin + intentional legacy removals (404).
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

    let req_login = response_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/settings/require-login")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(req_login["requireLogin"], true);

    for removed in [
        "/api/auth/status",
        "/api/auth/reset-password",
        "/api/init",
        "/api/shutdown",
        "/api/version/shutdown",
        "/api/version/update",
        "/api/settings/proxy-test",
        "/api/cli-tools/antigravity-mitm",
        "/api/cli-tools/antigravity-mitm/alias",
    ] {
        let method = if removed.contains("status")
            || removed.contains("init")
            || removed.contains("antigravity-mitm")
        {
            Method::GET
        } else {
            Method::POST
        };
        let res = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(removed)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            res.status(),
            StatusCode::NOT_FOUND,
            "removed route {removed} must stay closed"
        );
    }

    // 2. Session auth, wrong password denial, CSRF extraction.
    let bad_login = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ORIGIN, ORIGIN_VALUE)
                .header("sec-fetch-site", "same-origin")
                .body(Body::from(r#"{"password":"wrong-password"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_login.status(), StatusCode::UNAUTHORIZED);

    let ok_login = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::POST)
                .uri("/api/auth/login")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ORIGIN, ORIGIN_VALUE)
                .header("sec-fetch-site", "same-origin")
                .body(Body::from(format!(r#"{{"password":"{PASSWORD}"}}"#)))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ok_login.status(), StatusCode::OK);
    let cookie = cookie_from(&ok_login);

    let session_body = response_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/auth/session")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(session_body["authenticated"], true);

    let csrf_body = response_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/auth/csrf")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    let csrf = csrf_body["csrfToken"].as_str().unwrap().to_owned();

    // 3. T0.10 alias ordering fix via PUT /api/models + CSRF/auth enforcement.
    let no_csrf_models = router
        .clone()
        .oneshot(
            Request::builder()
                .method(Method::PUT)
                .uri("/api/models")
                .header(header::CONTENT_TYPE, "application/json")
                .header(header::ORIGIN, ORIGIN_VALUE)
                .header("sec-fetch-site", "same-origin")
                .header(header::COOKIE, &cookie)
                .body(Body::from(r#"{"alias":"fast","model":"openai/gpt-4o"}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(no_csrf_models.status(), StatusCode::UNAUTHORIZED);

    let put_models = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/models",
            &cookie,
            &csrf,
            json!({"alias": "fast", "model": "openai/gpt-4o"}),
        ))
        .await
        .unwrap();
    assert_eq!(put_models.status(), StatusCode::OK);
    assert_eq!(
        db.get_alias("fast").await.unwrap().as_deref(),
        Some("openai/gpt-4o")
    );
    assert_eq!(db.get_alias("openai/gpt-4o").await.unwrap(), None);

    // 4. API key creation + metadata-only projection + model allowlist.
    let post_key = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/keys",
            &cookie,
            &csrf,
            json!({
                "id": "k-corpus",
                "name": "Corpus Key",
                "plaintextKey": "sk-corpus-secret-1",
                "accessRestricted": true,
                "accessAllow": ["openai/*", "fast"]
            }),
        ))
        .await
        .unwrap();
    assert_eq!(post_key.status(), StatusCode::CREATED);
    let post_key_txt = String::from_utf8(
        to_bytes(post_key.into_body(), 16 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!post_key_txt.contains("sk-corpus-secret-1"));

    // 5. Providers, provider-nodes & proxy-pools save/validate SSRF rejection + secret redaction.
    let bad_provider = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/providers",
            &cookie,
            &csrf,
            json!({
                "id": "p-bad",
                "provider": "openai",
                "name": "SSRF Probe",
                "data": { "apiKey": "sk-never", "baseUrl": "http://169.254.169.254/latest/meta-data" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(bad_provider.status(), StatusCode::BAD_REQUEST);

    let good_provider = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/providers",
            &cookie,
            &csrf,
            json!({
                "id": "p-good",
                "provider": "openai",
                "name": "Public OpenAI",
                "data": { "apiKey": "sk-upstream-secret-corpus", "baseUrl": "https://api.example.test/v1" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(good_provider.status(), StatusCode::CREATED);
    let good_provider_txt = String::from_utf8(
        to_bytes(good_provider.into_body(), 16 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!good_provider_txt.contains("sk-upstream-secret-corpus"));

    let put_provider = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/providers/p-good",
            &cookie,
            &csrf,
            json!({
                "provider": "openai",
                "name": "Updated OpenAI",
                "data": { "apiKey": "sk-upstream-secret-2", "baseUrl": "https://api.example.test/v1" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(put_provider.status(), StatusCode::OK);
    let put_provider_txt = String::from_utf8(
        to_bytes(put_provider.into_body(), 16 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!put_provider_txt.contains("sk-upstream-secret-2"));

    let node_ssrf_post = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/provider-nodes",
            &cookie,
            &csrf,
            json!({
                "id": "n-ssrf",
                "type": "openai-compatible",
                "name": "SSRF Node",
                "data": {
                    "baseUrl": "https://api.example.test/v1",
                    "endpointUrl": "http://169.254.169.254/latest/meta-data"
                }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(node_ssrf_post.status(), StatusCode::BAD_REQUEST);

    let node_post = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/provider-nodes",
            &cookie,
            &csrf,
            json!({
                "id": "n-good",
                "type": "openai-compatible",
                "name": "Example Node",
                "data": { "baseUrl": "https://api.example.test/v1" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(node_post.status(), StatusCode::CREATED);

    let node_put = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/provider-nodes/n-good",
            &cookie,
            &csrf,
            json!({
                "type": "openai-compatible",
                "name": "Renamed Node",
                "data": { "baseUrl": "https://api.example.test/v1" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(node_put.status(), StatusCode::OK);
    let node_put_json = response_json(node_put).await;
    assert!(node_put_json["node"]["createdAt"].as_str().is_some());

    let pool_post = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/proxy-pools",
            &cookie,
            &csrf,
            json!({
                "id": "pool-good",
                "isActive": true,
                "data": { "proxyUrl": "https://api.example.test:8443", "password": "proxy-secret-value" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(pool_post.status(), StatusCode::CREATED);
    let pool_txt = String::from_utf8(
        to_bytes(pool_post.into_body(), 16 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!pool_txt.contains("proxy-secret-value"));

    let pool_put = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/proxy-pools/pool-good",
            &cookie,
            &csrf,
            json!({
                "isActive": false,
                "testStatus": "ok",
                "data": { "proxyUrl": "https://api.example.test:8443", "password": "proxy-secret-updated" }
            }),
        ))
        .await
        .unwrap();
    assert_eq!(pool_put.status(), StatusCode::OK);
    let pool_put_txt = String::from_utf8(
        to_bytes(pool_put.into_body(), 16 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!pool_put_txt.contains("proxy-secret-updated"));

    let combo_post = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/combos",
            &cookie,
            &csrf,
            json!({
                "id": "combo-1",
                "name": "default-combo",
                "kind": "fallback",
                "models": ["fast"]
            }),
        ))
        .await
        .unwrap();
    assert_eq!(combo_post.status(), StatusCode::CREATED);
    let combo_post_json = response_json(combo_post).await;
    assert!(combo_post_json["combo"]["createdAt"].as_str().is_some());

    let combo_get = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/combos/combo-1")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(combo_get.status(), StatusCode::OK);

    let combo_put = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/combos/combo-1",
            &cookie,
            &csrf,
            json!({
                "name": "updated-combo",
                "kind": "round-robin",
                "models": ["fast", "openai/gpt-4o"]
            }),
        ))
        .await
        .unwrap();
    assert_eq!(combo_put.status(), StatusCode::OK);

    let key_put = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/keys/k-corpus",
            &cookie,
            &csrf,
            json!({
                "name": "Renamed Corpus Key",
                "isActive": true
            }),
        ))
        .await
        .unwrap();
    assert_eq!(key_put.status(), StatusCode::OK);
    let key_put_json = response_json(key_put).await;
    assert_eq!(key_put_json["apiKey"]["name"], "Renamed Corpus Key");
    assert!(key_put_json["apiKey"].get("plaintextKey").is_none());

    let put_alias = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/models/alias",
            &cookie,
            &csrf,
            json!({"alias": "temp-alias", "model": "openai/gpt-4o-mini"}),
        ))
        .await
        .unwrap();
    assert_eq!(put_alias.status(), StatusCode::OK);

    let get_alias = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/models/alias/temp-alias")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_alias.status(), StatusCode::OK);

    let del_alias_body = router
        .clone()
        .oneshot(session_json_req(
            Method::DELETE,
            "/api/models/alias",
            &cookie,
            &csrf,
            json!({"alias": "temp-alias"}),
        ))
        .await
        .unwrap();
    assert_eq!(del_alias_body.status(), StatusCode::OK);

    // Pricing routes require session + CSRF and validate finite non-negative rates.
    let pricing_unauth = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/pricing")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pricing_unauth.status(), StatusCode::UNAUTHORIZED);

    let pricing_get = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/pricing")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(pricing_get.status(), StatusCode::OK);

    let pricing_patch = router
        .clone()
        .oneshot(session_json_req(
            Method::PATCH,
            "/api/pricing",
            &cookie,
            &csrf,
            json!({"rates": {"openai/gpt-4o": {"input": 3.0, "output": 12.0}}}),
        ))
        .await
        .unwrap();
    assert_eq!(pricing_patch.status(), StatusCode::OK);

    let pricing_del = router
        .clone()
        .oneshot(session_json_req(
            Method::DELETE,
            "/api/pricing",
            &cookie,
            &csrf,
            json!({"model": "openai/gpt-4o"}),
        ))
        .await
        .unwrap();
    assert_eq!(pricing_del.status(), StatusCode::OK);

    let pool_test_missing = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/proxy-pools/nonexistent/test",
            &cookie,
            &csrf,
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(pool_test_missing.status(), StatusCode::NOT_FOUND);

    let _ = router
        .clone()
        .oneshot(session_json_req(
            Method::PUT,
            "/api/models/alias",
            &cookie,
            &csrf,
            json!({"alias": "temp-alias-2", "model": "openai/gpt-4o-mini"}),
        ))
        .await
        .unwrap();
    let del_alias_path = router
        .clone()
        .oneshot(session_json_req(
            Method::DELETE,
            "/api/models/alias/temp-alias-2",
            &cookie,
            &csrf,
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(del_alias_path.status(), StatusCode::OK);

    // 6. Settings mitmSudoConfigured redaction & database strict re-auth / atomic rollback.
    db.set_mitm_sudo_encrypted_for_test("rtxe:v1:opaque-ciphertext")
        .await
        .unwrap();
    let settings_json = response_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/settings")
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(settings_json["mitmSudoConfigured"], true);
    assert!(settings_json.get("mitmSudoPassword").is_none());

    let db_export_no_reauth = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/settings/database")
                .header(header::COOKIE, &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(db_export_no_reauth.status(), StatusCode::UNAUTHORIZED);

    let db_export_ok = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/settings/database")
                .header(header::COOKIE, &cookie)
                .header(REAUTH_PASSWORD_HEADER, PASSWORD)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(db_export_ok.status(), StatusCode::OK);
    let export_text = String::from_utf8(
        to_bytes(db_export_ok.into_body(), 256 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!export_text.contains("sk-upstream-secret-2"));
    assert!(!export_text.contains("sk-corpus-secret-1"));
    assert!(!export_text.contains("proxy-secret-updated"));

    let mut bad_import = session_json_req(
        Method::POST,
        "/api/settings/database",
        &cookie,
        &csrf,
        json!({"schemaVersion": 999}),
    );
    bad_import
        .headers_mut()
        .insert(REAUTH_PASSWORD_HEADER, HeaderValue::from_static(PASSWORD));
    assert_eq!(
        router.clone().oneshot(bad_import).await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    // Rollback check: prior provider connection survived failed import.
    assert!(
        db.get_provider_connection_redacted("p-good")
            .await
            .unwrap()
            .is_some()
    );

    // 7. Public LLM /v1/* & /api/v1/* contracts: count_tokens, web/fetch SSRF, models/v1beta, and error matrix.
    for uri in [
        "/v1",
        "/api/v1",
        "/v1/models",
        "/api/v1/models",
        "/v1/models/info",
        "/v1beta/models",
    ] {
        let unauth = router
            .clone()
            .oneshot(Request::builder().uri(uri).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);
        let auth = router
            .clone()
            .oneshot(
                Request::builder()
                    .uri(uri)
                    .header(header::AUTHORIZATION, "Bearer sk-corpus-secret-1")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(auth.status(), StatusCode::OK);
    }

    let ct_res = response_json(
        router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/api/v1/messages/count_tokens")
                    .header("x-api-key", "sk-corpus-secret-1")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(
                        r#"{"model":"fast","messages":[{"role":"user","content":"corpus"}]}"#,
                    ))
                    .unwrap(),
            )
            .await
            .unwrap(),
    )
    .await;
    assert_eq!(ct_res["input_tokens"], 16); // 63 chars => ceil(63 / 4) = 16

    for blocked in [
        "http://127.0.0.1:8080/admin",
        "http://169.254.169.254/latest/meta-data",
        "http://10.0.0.1/internal",
        "file:///etc/passwd",
    ] {
        let wf = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri("/v1/web/fetch")
                    .header(header::AUTHORIZATION, "Bearer sk-corpus-secret-1")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(format!(r#"{{"url":"{blocked}"}}"#)))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            wf.status(),
            StatusCode::BAD_REQUEST,
            "SSRF guard must block {blocked}"
        );
    }

    // Auth/error matrix on /v1/{chat/completions,messages,responses,responses/compact}.
    for endpoint in [
        "/v1/chat/completions",
        "/v1/messages",
        "/v1/responses",
        "/v1/responses/compact",
    ] {
        let missing_key = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(endpoint)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from("{}"))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(missing_key.status(), StatusCode::UNAUTHORIZED);

        let bad_payload = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(endpoint)
                    .header(header::AUTHORIZATION, "Bearer sk-corpus-secret-1")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"model":"openai/gpt-4o"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(bad_payload.status(), StatusCode::BAD_REQUEST);

        let forbidden_model = router
            .clone()
            .oneshot(
                Request::builder()
                    .method(Method::POST)
                    .uri(endpoint)
                    .header(header::AUTHORIZATION, "Bearer sk-corpus-secret-1")
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(r#"{"model":"anthropic/claude-opus","messages":[{"role":"user","content":"x"}],"input":"x"}"#))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(forbidden_model.status(), StatusCode::FORBIDDEN);
    }

    // 8. Usage request-details redaction & logout CSRF flow.
    db.record_usage_and_detail(&UsageRecordInput {
        timestamp: "2026-12-10T01:00:00Z".to_owned(),
        date_key: "2026-12-10".to_owned(),
        provider: Some("openai".to_owned()),
        model: Some("gpt-4o".to_owned()),
        connection_id: Some("p-good".to_owned()),
        api_key_id: Some("k-corpus".to_owned()),
        endpoint: Some("/v1/chat/completions".to_owned()),
        prompt_tokens: 10,
        completion_tokens: 4,
        cost: 0.01,
        detail_id: "det-corpus-1".to_owned(),
        status: 200,
        detail_data: json!({
            "request": { "headers": { "authorization": "Bearer sk-corpus-secret-1" } }
        }),
    })
    .await
    .unwrap();

    for uri in [
        "/api/usage",
        "/api/usage/stats",
        "/api/usage/history",
        "/api/usage/request-details",
    ] {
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
                    .header(header::COOKIE, &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(ok.status(), StatusCode::OK);
        let text =
            String::from_utf8(to_bytes(ok.into_body(), 64 * 1024).await.unwrap().to_vec()).unwrap();
        assert!(!text.contains("sk-corpus-secret-1"));
    }

    // Re-check database export AFTER requestDetails and proxyPools writes to confirm zero secret leakage, then verify DELETE endpoints.
    let export_after = router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/settings/database")
                .header(header::COOKIE, &cookie)
                .header(REAUTH_PASSWORD_HEADER, PASSWORD)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(export_after.status(), StatusCode::OK);
    let export_after_txt = String::from_utf8(
        to_bytes(export_after.into_body(), 256 * 1024)
            .await
            .unwrap()
            .to_vec(),
    )
    .unwrap();
    assert!(!export_after_txt.contains("sk-corpus-secret-1"));
    assert!(!export_after_txt.contains("proxy-secret-updated"));
    assert!(!export_after_txt.contains("sk-upstream-secret-2"));

    for (del_uri, get_uri) in [
        ("/api/combos/combo-1", Some("/api/combos/combo-1")),
        (
            "/api/proxy-pools/pool-good",
            Some("/api/proxy-pools/pool-good"),
        ),
        ("/api/providers/p-good", Some("/api/providers/p-good")),
        ("/api/provider-nodes/n-good", None),
        ("/api/keys/k-corpus", Some("/api/keys/k-corpus")),
    ] {
        let del = router
            .clone()
            .oneshot(session_json_req(
                Method::DELETE,
                del_uri,
                &cookie,
                &csrf,
                json!({}),
            ))
            .await
            .unwrap();
        assert_eq!(del.status(), StatusCode::OK, "failed DELETE {del_uri}");
        if let Some(check_get) = get_uri {
            let gone = router
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(check_get)
                        .header(header::COOKIE, &cookie)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(
                gone.status(),
                StatusCode::NOT_FOUND,
                "expected 404 after delete on {check_get}"
            );
        }
    }

    // Logout closes the session cleanly.
    let logout = router
        .clone()
        .oneshot(session_json_req(
            Method::POST,
            "/api/auth/logout",
            &cookie,
            &csrf,
            json!({}),
        ))
        .await
        .unwrap();
    assert_eq!(logout.status(), StatusCode::OK);

    db.close().await;
    let _ = fs::remove_dir_all(&root);
}
