# P5 — Historical 176-Route Cutover Matrix

Cross-checked against `audit/API_ROUTE_APPENDIX.md` (176 routes) and machine-verified by `apps/server/tests/compatibility_corpus.rs`.

- **Posture:** `CORE_RUST_READY_WITH_EXPLICIT_DEVIATIONS` (`NOT_READY_FOR_FULL_LEGACY_CUTOVER` for deferred subsystems)
- **NATIVE_VERIFIED:** 35 routes (runtime-verified in Rust server tests + `compatibility_corpus.rs`)
- **INTENTIONAL_SECURITY_CHANGE:** 9 routes (explicitly superseded/closed per T0.3/T0.4/T0.6/T0.7/T0.9/T0.10)
- **DEFERRED_OUT_OF_CORE:** 132 routes (explicitly excluded outside MVP core: CLI tools, OAuth browser/import, pxpipe, headroom, tunnel, SaaS deploys, MCP, media/embeddings/video/search/SSO)
- **Total historical appendix coverage:** 176 / 176 routes

| # | Historical Route | Methods (Legacy) | Disposition | Verification / Evidence | Rationale / Cutover Notes |
|---|---|---|---|---|---|
| 1 | /api/auth/login | POST | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native PBKDF2+timingSafeEqual login with HttpOnly cookie + peer rate limit (T0.3/T0.9) |
| 2 | /api/auth/logout | POST | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native CSRF+Origin logout clearing session cookie (T0.4) |
| 3 | /api/auth/oidc/callback | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | OIDC enterprise SSO deferred outside MVP core |
| 4 | /api/auth/oidc/start | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | OIDC enterprise SSO deferred outside MVP core |
| 5 | /api/auth/oidc/test | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | OIDC enterprise SSO deferred outside MVP core |
| 6 | /api/auth/reset-password | POST | `INTENTIONAL_SECURITY_CHANGE` | `tests/compatibility_corpus.rs` (closure + replacement checks) | Removed unauthenticated/local-only password reset backdoor (T0.3/T0.9 fail-closed auth) |
| 7 | /api/auth/saml/acs | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | SAML enterprise SSO deferred outside MVP core |
| 8 | /api/auth/saml/metadata | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | SAML enterprise SSO deferred outside MVP core |
| 9 | /api/auth/saml/start | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | SAML enterprise SSO deferred outside MVP core |
| 10 | /api/auth/saml/test | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | SAML enterprise SSO deferred outside MVP core |
| 11 | /api/auth/status | GET | `INTENTIONAL_SECURITY_CHANGE` | `tests/compatibility_corpus.rs` (closure + replacement checks) | Replaced by authenticated GET /api/auth/session + GET /api/auth/csrf without leaking settings metadata (T0.4/T0.9) |
| 12 | /api/cli-tools/all-statuses | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI tool integration status deferred outside MVP core |
| 13 | /api/cli-tools/antigravity-mitm | GET,POST,PATCH,DELETE | `INTENTIONAL_SECURITY_CHANGE` | `tests/compatibility_corpus.rs` (closure + replacement checks) | MITM sidecar & plaintext sudo password exposure eliminated; only mitmSudoConfigured boolean kept via /api/settings (T0.6/T0.9) |
| 14 | /api/cli-tools/antigravity-mitm/alias | GET,PUT | `INTENTIONAL_SECURITY_CHANGE` | `tests/compatibility_corpus.rs` (closure + replacement checks) | MITM sidecar local-only alias bypass removed; core aliases managed via authenticated /api/models/alias (T0.6/T0.10) |
| 15 | /api/cli-tools/claude-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 16 | /api/cli-tools/cline-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 17 | /api/cli-tools/codewhale-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 18 | /api/cli-tools/codex-profiles | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI profile integration deferred outside MVP core |
| 19 | /api/cli-tools/codex-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 20 | /api/cli-tools/copilot-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 21 | /api/cli-tools/cowork-mcp-registry | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | External MCP registry fetch deferred outside MVP core |
| 22 | /api/cli-tools/cowork-mcp-tools | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | External MCP tool invocation deferred outside MVP core |
| 23 | /api/cli-tools/cowork-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI settings integration deferred outside MVP core |
| 24 | /api/cli-tools/crush-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 25 | /api/cli-tools/deepseek-tui-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 26 | /api/cli-tools/devin-settings | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 27 | /api/cli-tools/droid-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 28 | /api/cli-tools/forge-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 29 | /api/cli-tools/grok-build-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 30 | /api/cli-tools/hermes-profiles | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI profile integration deferred outside MVP core |
| 31 | /api/cli-tools/hermes-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 32 | /api/cli-tools/jcode-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 33 | /api/cli-tools/kilo-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 34 | /api/cli-tools/omp-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 35 | /api/cli-tools/openclaw-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 36 | /api/cli-tools/opencode-settings | GET,POST,PATCH,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 37 | /api/cli-tools/pi-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 38 | /api/cli-tools/smelt-settings | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host CLI file/process integration deferred outside MVP core |
| 39 | /api/combos | GET,POST | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native SQLite combo listing & creation with session+CSRF auth |
| 40 | /api/combos/[id] | GET,PUT,DELETE | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native SQLite GET/PUT/DELETE combo by id via /api/combos/{id} |
| 41 | /api/combos/presets | GET,POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | UI preset catalog deferred outside MVP core |
| 42 | /api/headroom/extras | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Headroom sidecar proxy deferred outside MVP core |
| 43 | /api/headroom/proxy/[...path] | GET,HEAD,POST,PUT,PATCH,DELETE,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Headroom wildcard reverse proxy deferred outside MVP core (high SSRF/sidecar surface) |
| 44 | /api/headroom/restart | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Headroom process lifecycle deferred outside MVP core |
| 45 | /api/headroom/start | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Headroom process lifecycle deferred outside MVP core |
| 46 | /api/headroom/status | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Headroom status deferred outside MVP core |
| 47 | /api/headroom/stop | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Headroom process lifecycle deferred outside MVP core |
| 48 | /api/health | GET,OPTIONS | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native unauthenticated 204 No Content health probe |
| 49 | /api/init | GET | `INTENTIONAL_SECURITY_CHANGE` | `tests/compatibility_corpus.rs` (closure + replacement checks) | Replaced legacy Next.js initialization trigger with SvelteKit SPA + fail-closed /api/auth/session & /api/health (T0.9) |
| 50 | /api/keys | GET,POST | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native AES-GCM encrypted API key creation and metadata-only listing |
| 51 | /api/keys/[id] | GET,PUT,DELETE | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native metadata-only GET/PUT/DELETE /api/keys/{id} without exposing plaintext secret |
| 52 | /api/locale | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Server locale cookie endpoint deferred to SvelteKit frontend UI |
| 53 | /api/mcp/[plugin]/message | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | MCP host plugin bridge deferred outside MVP core |
| 54 | /api/mcp/[plugin]/sse | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | MCP host plugin SSE bridge deferred outside MVP core |
| 55 | /api/media-providers/tts/deepgram/voices | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Media TTS voice discovery deferred outside MVP core |
| 56 | /api/media-providers/tts/elevenlabs/models | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Media TTS model discovery deferred outside MVP core |
| 57 | /api/media-providers/tts/elevenlabs/voices | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Media TTS voice discovery deferred outside MVP core |
| 58 | /api/media-providers/tts/inworld/voices | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Media TTS voice discovery deferred outside MVP core |
| 59 | /api/media-providers/tts/minimax/voices | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Media TTS voice discovery deferred outside MVP core |
| 60 | /api/media-providers/tts/voices | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Media TTS voice catalog deferred outside MVP core |
| 61 | /api/models | GET,PUT | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native GET/PUT /api/models fixing T0.10 (alias, model) argument order with fail-closed auth+CSRF |
| 62 | /api/models/alias | GET,PUT,DELETE | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native PUT/GET/DELETE model alias persistence via SQLite kv scope model_aliases |
| 63 | /api/models/availability | GET,POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Cooldown/availability management UI helper deferred outside MVP core |
| 64 | /api/models/catalog-sync | GET,POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Remote model catalog sync deferred outside MVP core |
| 65 | /api/models/custom | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Custom model registry CRUD deferred outside MVP core |
| 66 | /api/models/disabled | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Disabled models list deferred outside MVP core |
| 67 | /api/models/test | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Interactive model probe deferred outside MVP core |
| 68 | /api/oauth/[provider]/[action] | GET,POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Interactive provider OAuth browser flow deferred outside MVP core |
| 69 | /api/oauth/codex/bulk-import | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | CLI credential import flow deferred outside MVP core |
| 70 | /api/oauth/codex/import-token | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | CLI credential import flow deferred outside MVP core |
| 71 | /api/oauth/commandcode/auto-import | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Local filesystem auto-import deferred outside MVP core |
| 72 | /api/oauth/cursor/auto-import | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Local filesystem/process auto-import deferred outside MVP core |
| 73 | /api/oauth/cursor/import | GET,POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | CLI credential import flow deferred outside MVP core |
| 74 | /api/oauth/gitlab/pat | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | GitLab PAT exchange deferred outside MVP core |
| 75 | /api/oauth/grok-cli/bulk-import | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | CLI credential import flow deferred outside MVP core |
| 76 | /api/oauth/iflow/cookie | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Cookie token import flow deferred outside MVP core |
| 77 | /api/oauth/kiro/api-key | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Kiro token import flow deferred outside MVP core |
| 78 | /api/oauth/kiro/auto-import | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Local filesystem auto-import deferred outside MVP core |
| 79 | /api/oauth/kiro/import | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Kiro token import flow deferred outside MVP core |
| 80 | /api/oauth/kiro/import-cli-proxy | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Kiro CLI proxy import deferred outside MVP core |
| 81 | /api/oauth/kiro/social-authorize | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Kiro browser authorize deferred outside MVP core |
| 82 | /api/oauth/kiro/social-exchange | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Kiro browser exchange deferred outside MVP core |
| 83 | /api/oauth/xiaomi-mimo/api-key | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Xiaomi MiMo key import deferred outside MVP core |
| 84 | /api/oauth/xiaomi-mimo/auto-import | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Local filesystem auto-import deferred outside MVP core |
| 85 | /api/oauth/xiaomi-mimo/login/start | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Browser login poll deferred outside MVP core |
| 86 | /api/oauth/xiaomi-mimo/login/status | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Browser login status poll deferred outside MVP core |
| 87 | /api/oauth/zed/auto-import | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Local filesystem auto-import deferred outside MVP core |
| 88 | /api/oauth/zed/import | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Zed credential import deferred outside MVP core |
| 89 | /api/pricing | GET,PATCH,DELETE | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native GET/PATCH/DELETE /api/pricing rate table & overrides (P11) |
| 90 | /api/provider-nodes | GET,POST | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native GET/POST provider-nodes with save-boundary SSRF guard (P3) |
| 91 | /api/provider-nodes/[id] | PUT,DELETE | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native PUT/DELETE provider-nodes/{id} with SSRF guard (P5) |
| 92 | /api/provider-nodes/validate | POST | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native session+CSRF+OutboundClient SSRF-guarded node validator (P3) |
| 93 | /api/providers | GET,POST | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native AES-GCM encrypted POST + redacted GET provider connections (P5) |
| 94 | /api/providers/[id] | GET,PUT,DELETE | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native redacted GET/PUT/DELETE provider connection by id (P5) |
| 95 | /api/providers/[id]/models | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Upstream per-connection model discovery deferred outside MVP core |
| 96 | /api/providers/[id]/overrides | GET,PUT | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Per-provider header/model override map deferred outside MVP core |
| 97 | /api/providers/[id]/test | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Stored-connection probe deferred; validate endpoint covers SSRF-guarded check |
| 98 | /api/providers/[id]/test-models | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Per-model batch test deferred outside MVP core |
| 99 | /api/providers/client | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Frontend client helper metadata deferred outside MVP core |
| 100 | /api/providers/kilo/free-models | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Third-party Kilo catalog proxy deferred outside MVP core |
| 101 | /api/providers/suggested-models | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Upstream model suggestion proxy deferred outside MVP core |
| 102 | /api/providers/test-batch | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Batch provider test deferred outside MVP core |
| 103 | /api/providers/validate | POST | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native session+CSRF+OutboundClient SSRF-guarded provider validator (P3) |
| 104 | /api/providers/web-login | GET,POST,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Interactive browser web-login flow deferred outside MVP core |
| 105 | /api/proxy-pools | GET,POST | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native GET/POST proxy-pools with SSRF URL validation and secret redaction (P5) |
| 106 | /api/proxy-pools/[id] | GET,PUT,DELETE | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native GET/PUT/DELETE proxy-pools/{id} with SSRF validation (P5) |
| 107 | /api/proxy-pools/[id]/test | POST | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native POST /api/proxy-pools/{id}/test SSRF-guarded probe persisting testStatus (P11) |
| 108 | /api/proxy-pools/cloudflare-deploy | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | External SaaS worker deployment deferred outside MVP core |
| 109 | /api/proxy-pools/deno-deploy | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | External SaaS worker deployment deferred outside MVP core |
| 110 | /api/proxy-pools/netlify-deploy | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | External SaaS function deployment deferred outside MVP core |
| 111 | /api/proxy-pools/vercel-deploy | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | External SaaS function deployment deferred outside MVP core |
| 112 | /api/pxpipe/health | GET,POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Pxpipe sidecar binary management deferred outside MVP core |
| 113 | /api/pxpipe/install | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Pxpipe sidecar binary management deferred outside MVP core |
| 114 | /api/pxpipe/logs | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Pxpipe sidecar binary logs deferred outside MVP core |
| 115 | /api/pxpipe/restart | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Pxpipe sidecar process control deferred outside MVP core |
| 116 | /api/pxpipe/start | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Pxpipe sidecar process control deferred outside MVP core |
| 117 | /api/pxpipe/stats | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Pxpipe sidecar stats deferred outside MVP core |
| 118 | /api/pxpipe/status | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Pxpipe sidecar status deferred outside MVP core |
| 119 | /api/pxpipe/stop | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Pxpipe sidecar process control deferred outside MVP core |
| 120 | /api/settings | GET,PATCH | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native settings GET/PATCH with mitmSudoConfigured redaction (T0.6) |
| 121 | /api/settings/database | GET,POST | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native strict re-auth + CSRF database export & atomic rollback import (P2) |
| 122 | /api/settings/proxy-test | POST | `INTENTIONAL_SECURITY_CHANGE` | `tests/compatibility_corpus.rs` (closure + replacement checks) | Replaced arbitrary proxy probe with strict session+CSRF SSRF-pinned /api/provider-nodes/validate and /api/providers/validate (T0.7) |
| 123 | /api/settings/require-login | GET | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native fail-closed endpoint reporting requireLogin=true (T0.9) |
| 124 | /api/shutdown | POST | `INTENTIONAL_SECURITY_CHANGE` | `tests/compatibility_corpus.rs` (closure + replacement checks) | Disabled HTTP-triggered server process shutdown endpoint from web API (T0.9 OS lifecycle separation) |
| 125 | /api/tags | GET,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Ollama-compatible model tags endpoint deferred outside MVP core |
| 126 | /api/translator/console-logs | GET,DELETE | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Dashboard translator playground logs deferred outside MVP core |
| 127 | /api/translator/console-logs/stream | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Dashboard translator playground SSE deferred outside MVP core |
| 128 | /api/translator/load | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Dashboard translator playground loader deferred outside MVP core |
| 129 | /api/translator/save | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Dashboard translator playground saver deferred outside MVP core |
| 130 | /api/translator/send | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Dashboard translator playground live send deferred outside MVP core |
| 131 | /api/translator/translate | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Dashboard translator playground preview deferred outside MVP core |
| 132 | /api/tunnel/disable | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | External tunnel lifecycle deferred outside MVP core |
| 133 | /api/tunnel/enable | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | External tunnel lifecycle deferred outside MVP core |
| 134 | /api/tunnel/status | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | External tunnel status deferred outside MVP core |
| 135 | /api/tunnel/tailscale-check | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host Tailscale binary inspection deferred outside MVP core |
| 136 | /api/tunnel/tailscale-disable | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host Tailscale lifecycle deferred outside MVP core |
| 137 | /api/tunnel/tailscale-enable | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host Tailscale lifecycle deferred outside MVP core |
| 138 | /api/tunnel/tailscale-install | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Host Tailscale installer deferred outside MVP core |
| 139 | /api/usage/[connectionId] | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Provider-specific quota query deferred outside MVP core |
| 140 | /api/usage/[connectionId]/claude-reset | POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Claude quota reset helper deferred outside MVP core |
| 141 | /api/usage/[connectionId]/codex-reset-credits | GET,POST | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Codex credit reset helper deferred outside MVP core |
| 142 | /api/usage/chart | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Aggregated chart buckets deferred; core summary served at /api/usage |
| 143 | /api/usage/history | GET | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native session-authenticated SQLite usageHistory list endpoint |
| 144 | /api/usage/logs | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Log file viewer endpoint deferred outside MVP core |
| 145 | /api/usage/providers | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Per-provider rollup breakdown deferred outside MVP core |
| 146 | /api/usage/request-details | GET | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native session-authenticated requestDetails list with recursive header/secret redaction |
| 147 | /api/usage/request-logs | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Raw flat request-logs tail deferred outside MVP core |
| 148 | /api/usage/stats | GET | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native session-authenticated usage summary stats & daily rollup |
| 149 | /api/usage/stream | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Live usage SSE tail deferred outside MVP core |
| 150 | /api/v1 | GET,OPTIONS | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native API-key-authenticated gateway capability index (/v1 & /api/v1) |
| 151 | /api/v1/api/chat | POST,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Legacy duplicate /api/v1/api/chat alias replaced by canonical /v1/chat/completions |
| 152 | /api/v1/audio/speech | POST,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Text-to-speech modality deferred outside text/tool-calling MVP core |
| 153 | /api/v1/audio/transcriptions | POST,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Speech-to-text multipart modality deferred outside MVP core |
| 154 | /api/v1/audio/voices | GET,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Audio voice discovery deferred outside MVP core |
| 155 | /api/v1/chat/completions | POST,OPTIONS | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native OpenAI Chat Completions translator, streaming SSE, fallback & usage metering |
| 156 | /api/v1/embeddings | POST,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Embeddings modality deferred outside chat/messages/responses MVP core |
| 157 | /api/v1/images/generations | POST,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Image generation modality deferred outside MVP core |
| 158 | /api/v1/messages | POST,OPTIONS | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native Claude Messages translator, SSE framing & cross-protocol fallback |
| 159 | /api/v1/messages/count_tokens | POST,OPTIONS | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native API-key-authenticated ceil(chars/4) token counter with invalid-JSON 400 |
| 160 | /api/v1/models | GET,OPTIONS | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native API-key-authenticated model catalog filtered by accessAllow |
| 161 | /api/v1/models/[...model] | GET,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Wildcard single-model metadata route deferred; list served at /v1/models/info |
| 162 | /api/v1/models/info | GET,OPTIONS | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native API-key-authenticated model info list filtered by accessAllow |
| 163 | /api/v1/responses | POST,OPTIONS | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native OpenAI Responses API translator, SSE framing & forced-SSE JSON aggregation |
| 164 | /api/v1/responses/compact | POST,OPTIONS | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native non-streaming Responses compact gateway dispatch with API-key auth |
| 165 | /api/v1/search | POST,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | External web search adapter deferred outside MVP core |
| 166 | /api/v1/systemone | POST,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | System One routing judge endpoint deferred outside MVP core |
| 167 | /api/v1/videos/[id] | GET,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Video generation job polling deferred outside MVP core |
| 168 | /api/v1/videos/edits | POST,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Video editing modality deferred outside MVP core |
| 169 | /api/v1/videos/extensions | POST,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Video extension modality deferred outside MVP core |
| 170 | /api/v1/videos/generations | POST,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Video generation modality deferred outside MVP core |
| 171 | /api/v1/web/fetch | POST,OPTIONS | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native API-key-authenticated OutboundClient SSRF-guarded fetch (/v1/web/fetch & /api/v1/web/fetch) |
| 172 | /api/v1beta/models | GET,OPTIONS | `NATIVE_VERIFIED` | `tests/compatibility_corpus.rs`, `api::tests` | Rust native API-key-authenticated Gemini-format model catalog filtered by accessAllow |
| 173 | /api/v1beta/models/[...path] | POST,OPTIONS | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | Gemini streaming/action pass-through deferred pending full Gemini translator integration |
| 174 | /api/version | GET | `DEFERRED_OUT_OF_CORE` | `tests/compatibility_corpus.rs` (manifest disposition lock) | NPM package version metadata endpoint deferred outside MVP core |
| 175 | /api/version/shutdown | POST | `INTENTIONAL_SECURITY_CHANGE` | `tests/compatibility_corpus.rs` (closure + replacement checks) | Disabled HTTP-triggered server shutdown from version endpoint (T0.9) |
| 176 | /api/version/update | POST | `INTENTIONAL_SECURITY_CHANGE` | `tests/compatibility_corpus.rs` (closure + replacement checks) | Disabled HTTP-triggered self-update execution from web API (T0.9 OS lifecycle boundary) |

## Additive Core Native Routes (Beyond Legacy 176 File List)

| Route | Methods | Purpose | Verification |
|---|---|---|---|
| `/api/auth/session` | GET | Authenticated session probe | `api::tests`, `tests/compatibility_corpus.rs`, Playwright `production-auth` |
| `/api/auth/csrf` | GET | Session-bound HMAC CSRF token issuance | `api::tests`, `tests/compatibility_corpus.rs`, Playwright `production-auth` |
| `/api/dashboard/chat/completions` | POST | Session+CSRF dashboard chat execution | `api::tests` |
| `/api/usage` | GET | Unified session-authenticated usage summary | `api::tests`, `tests/provider_execution.rs`, `tests/compatibility_corpus.rs` |
| `/api/api-keys` | GET,POST | Canonical alias alongside `/api/keys` | `api::tests`, `tests/provider_execution.rs` |
| `/v1/*` root aliases | GET,POST | Non-`/api`-prefixed OpenAI/Claude/Responses/web-fetch aliases | `api::tests`, `tests/provider_execution.rs`, `tests/compatibility_corpus.rs` |
