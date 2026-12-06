# API Compatibility Audit

## Method

Inventory generated from route handlers on the audit branch. The complete static route table is [`API_ROUTE_APPENDIX.md`](./API_ROUTE_APPENDIX.md): **176 route-handler files** are covered, including the `/api/v1` `GET,OPTIONS` re-export from the models handler and the catch-all `/api/headroom/proxy/[...path]` methods `GET,POST,PUT,PATCH,DELETE,HEAD,OPTIONS` (**V/VI**). Public compatibility claims below are backed by source symbols; unverified or inferred items are labeled **V/VI/I/U**. This is static coverage, not proof of deployed/runtime behavior (**U**).

## Compatibility surface (public, client-facing)

The route appendix is the authoritative static method/auth/contract table: [`API_ROUTE_APPENDIX.md`](./API_ROUTE_APPENDIX.md). The rewrite layer also exposes `/v1`, `/v1beta`, `/codex`, `/responses`, and `/systemone` public entry paths as mapped in `next.config.mjs:73-111` (**V**). Route-handler coverage must not be conflated with successful runtime or deployed-version compatibility (**U**).

| Endpoint group | Purpose | Auth/behavior | Evidence |
|---|---|---|---|
| `/v1/chat/completions` | OpenAI-compatible chat | Public prefix; handler-level key policy; supports combo/fallback | `dashboardGuard.js:38`; `src/sse/handlers/chat.js:38` |
| `/v1/messages` | Anthropic-format | Public prefix; Claude-format detection | `formats.js` endpoint detection; `dashboardGuard.js:38` |
| `/v1/responses`, `/v1/responses/compact` | OpenAI Responses / Codex shape | Public prefix; forced SSE→JSON when needed | `chatCore.js:532-539` |
| `/v1/models`, `/v1/models/[...model]`, `/v1/models/info` | Model listing/alias resolution | Public LLM API | route inventory |
| `/v1/embeddings` | Embeddings | Handled by `src/sse/handlers/embeddings.js` | route inventory |
| `/v1/images/generations` | Image generation | `imageGeneration.js` | route inventory |
| `/v1/audio/speech`, `/v1/audio/transcriptions`, `/v1/audio/voices` | TTS/STT/voices | tts/stt handlers | route inventory |
| `/v1/search`, `/v1/web/fetch` | Web/search tools with SSRF guard | public + guard | `src/sse/handlers/fetch.js:17,86`; `open-sse/handlers/search/callers.js:32,91`; source-verified guard paths |
| `/v1/systemone` | Smart routing/systemone | systemone handler/router service | `src/sse/services/systemoneRouter.js` |
| `/v1/videos/*` | Video generation | videoGeneration handler | route inventory |
| `/v1/messages/count_tokens` | Anthropic token counting | Mock estimate: invalid JSON 400; otherwise JSON `{input_tokens}` computed as `ceil(character_count / 4)` | `src/app/api/v1/messages/count_tokens/route.js:61-92`; source-verified, still needs compatibility fixture |
| `/v1beta/models*`, `/v1/api/chat` | Gemini/other compat variants | public prefixes | `dashboardGuard.js:38` |
| `/codex`, `/responses`, `/systemone` | Public compatibility rewrites | `/codex/:path*` and `/responses` rewrite to `/api/v1/responses`; `/systemone` rewrites to `/api/v1/systemone` (**V**). `/v1` and `/v1beta` (including root and catch-all forms) rewrite to `/api/v1` and `/api/v1beta`; `/v1/v1` compatibility rewrites also exist (**V**). | `next.config.mjs:73-111` |

## Management/auth surface (dashboard-facing)

Deny-by-default management routes admit a valid CLI token or `isAuthenticated`; `isAuthenticated` means a valid dashboard JWT **or** `settings.requireLogin === false` (`src/dashboardGuard.js:188-193,233-238`) (**V**). Always-protected routes instead require a valid CLI token or valid JWT, and local-only routes add the local/CLI gate. Public LLM middleware admission (local, valid CLI token, or valid API key) is separate from delegated handler-level key/model policy and is not described as handler policy (`dashboardGuard.js:141-165,221-238`) (**V**).

- `/api/auth/login|logout|status`, `/api/auth/oidc/{start,callback,test}`, `/api/auth/saml/{start,acs,metadata,test}`, `/api/auth/reset-password` (local-only).
- `/api/keys`, `/api/models/{alias,availability,catalog-sync,custom,disabled,test}`, `/api/providers/{id,{models,overrides,test,test-models},client,validate,web-login,suggested-models}`, `/api/provider-nodes/{[id],validate}`, `/api/proxy-pools`, `/api/combos`, `/api/pricing`, `/api/settings` (+ `/database`, `/require-login`), `/api/usage`, `/api/translator`, `/api/cli-tools/*` (large set of tool settings), `/api/headroom/{start,stop,status,restart,proxy,extras}`, `/api/mcp/{plugin}/{message,sse}`, `/api/media-providers/*`, `/api/tunnel/*`, `/api/shutdown`, `/api/version` (+ shutdown/update), `/api/tags`, `/api/health`, `/api/init`, `/api/locale`, `/api/pxpipe`.
- OAuth management: `/api/oauth/[provider]/[action]` plus provider-specific import/cookie/auto-import/lease routes (codex, cursor, kiro, zed, gitlab, grok-cli, iflow, xiaomi-mimo, commandcode, minimax-code).

## Error, status, and header contract (source-backed)

| Case | Status | Evidence |
|---|---|---|
| Invalid JSON body | 400 | `chat.js:40-45` |
| Missing API key when required | 401 | `chat.js:79-84` |
| Invalid API key | 401 | `chat.js:84-88` |
| Missing model | 400 | `chat.js:91-94` |
| Restricted key target | deny via keyAccess | `chat.js:96-101` |
| Unknown model/provider | 400 | `chat.js:263-265` |
| No active credentials | 404 | `chat.js:291-294` |
| All accounts rate-limited | 503 + retry headers | `chat.js:284-290` |
| Remaining account errors | last status/error | `chat.js:295-297` |
| Request-scoped Claude error | passthrough response | `chat.js:364-370` |
| Executor abort | 499 + "Request aborted" | `chatCore.js:430-452` |
| Executor failure | 502 provider error text | `chatCore.js:448-452` |
| Upstream non-ok | parsed upstream status + resetsAtMs | `chatCore.js:504-525` |
| Translation failure | 400 | `chatCore.js:225-228` |

Streaming behavior: providers may force SSE; JSON-preferring clients with `Accept: application/json` and no `stream:true` are served JSON (`chatCore.js:146-170`); Responses-format upstream is converted back to JSON when the client did not request streaming (`:536-539`). Per-model transports match client formats when declared (`:87-113`). Token-saver opt-out header is honored (`:133-134`).

## Security-relevant API notes

- **S-1 (source-verified, exploitability conditional):** `/api/settings/database` is always protected by middleware, but the route handler treats any non-empty `x-9r-cli-token` as sufficient to skip password re-auth (`src/app/api/settings/database/route.js:9-17,27-33`; middleware boundary `src/dashboardGuard.js:41-51,222-226`). A valid dashboard session can therefore bypass intended password re-auth; this is not an unauthenticated bypass based on the reviewed guard.
- **S-2 (source-verified):** database export returns the DB payload (`settings/database/route.js:14-25`), and the current SQLite schema has plaintext-looking API-key and JSON credential fields (`src/lib/db/schema.js:34-44,78-91`).
- **S-4 (source-verified, deployment-dependent):** provider-node creation persists configurable base URLs without the validation helper used by `provider-nodes/validate` (`src/app/api/provider-nodes/route.js:31-103`; compare `src/app/api/provider-nodes/validate/route.js:65-72`). This is an operator-configured SSRF risk; web fetch/search paths use separate SSRF guards.
- **S-3 (source-verified sanitization gap; secret presence conditional):** request-detail persistence sanitizes `request.headers`, not nested provider/response payload headers (`src/lib/db/repos/requestDetailsRepo.js:61-68,103-117`).
- **S-2a (source-verified; disclosure conditional):** `GET /api/settings` and successful `PATCH` responses remove only `password` and `oidcClientSecret`, so `mitmSudoEncrypted` is returned when stored; PATCH lines 42-43 strip only caller input (`src/app/api/settings/route.js:19-31,42-43,111-113`) (**V**). The repository persists and returns that field in settings JSON (`src/lib/db/repos/settingsRepo.js:74-127`), the MITM manager stores AES-256-GCM `iv:tag:ciphertext` under a machine-ID-derived key (`src/mitm/manager.js:97-100,154-180,194-223`), and raw DB export includes the settings row (`src/app/api/settings/database/route.js:14-25`) (**V**). This is distinct from S-2's plaintext API keys/provider credential data; runtime authorization and response tests are **U**.

## Client compatibility dispositions

- **MUST PRESERVE:** endpoint paths, method behaviors, status/error texts, retry-after semantics, SSE framing, Accept-based JSON fallback, model alias/combo resolution, count_tokens, embeddings/media paths, local/CLI/API-key distinctions.
- **MUST REIMPLEMENT:** exact translation edges for fragile formats, provider-specific executor protocols, forced-SSE conversions, RTK/headroom behavior (fixture-driven).
- **IMPROVE:** unify duplicate settings/auth routes, provide an OpenAPI specification and generated conformance tests, and redact protected settings responses.
- **MUST PRESERVE OR APPROVE A DEVIATION:** niche CLI settings routes, browser/web-cookie executors, tunnels, and pxpipe/headroom integrations may be feature-gated or low maturity, but cannot be silently omitted at cutover. Every mandatory scoped fixture must pass, or the deviation must be explicitly approved and documented before cutover (**I/U**).

## Known frontend/API gaps to verify at fix time

- Basic chat page posts to `/api/dashboard/chat/completions`; no matching route found in the inventory (`BasicChatPageClient.js:639`). Treat as broken until proven otherwise.
- The alias argument-order concern is in `PUT /api/models` (`src/app/api/models/route.js:92-116`), which calls `setModelAlias(model, alias)` although the repository function accepts `(alias, model)`; `/api/models/alias` itself calls the repository in the expected order. The conditional `mitmSudoEncrypted` ciphertext response exposure is source-verified; direct tests must establish runtime authorization and prevent regressions.

## Compatibility test plan linkage

Golden fixtures and reproduction steps live in `COMPATIBILITY_TEST_PLAN.md`; any Rust rewrite must satisfy them before cutover.
