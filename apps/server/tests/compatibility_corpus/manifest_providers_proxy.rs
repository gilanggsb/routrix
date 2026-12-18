use super::RouteDisposition;

pub(super) const ENTRIES: &[(&str, RouteDisposition, &str)] = &[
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
        RouteDisposition::NativeVerified,
        "Rust native session+OutboundClient SSRF-guarded upstream /models discovery",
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
];
