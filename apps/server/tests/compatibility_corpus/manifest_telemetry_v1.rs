use super::RouteDisposition;

pub(super) const ENTRIES: &[(&str, RouteDisposition, &str)] = &[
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
