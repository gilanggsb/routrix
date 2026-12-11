use super::RouteDisposition;

pub(super) const ENTRIES: &[(&str, RouteDisposition, &str)] = &[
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
];
