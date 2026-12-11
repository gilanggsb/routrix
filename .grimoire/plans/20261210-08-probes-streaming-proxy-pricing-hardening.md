<!-- plan
status: done
phase: 1 of 1
-->
# Plan: P11 Row-Level Probes, Streaming Multi-Turn Chat, Outbound Proxy Tunneling, Cost Metering & Hardening

**Goal:** Add row-level connection/node/proxy-pool test actions in the dashboard UI, add SSE streaming and multi-turn conversation history to `/dashboard/chat`, implement SSRF-safe outbound HTTP CONNECT proxy tunneling (`proxyUrl` & `proxyPools`), enable real token cost metering + `/api/pricing`, and complete the P9/P10 non-blocking hardening cleanups.
**Branch:** feat/initial-skeleton
**Previous phase:** `.grimoire/plans/20261210-07-centralize-routes-and-constants.md` (`done`, committed at `559c6df`)
**Next phase:** `.grimoire/plans/20261211-01-9router-db-import-and-prefix-routing.md` (`done`, independently APPROVED)

## Approved Decisions (2026-12-10)

1. **Proxy Pool Test Endpoint (`POST /api/proxy-pools/{id}/test`):** Approved activating and promoting `POST /api/proxy-pools/{id}/test` from `DEFERRED_OUT_OF_CORE` to `NATIVE_VERIFIED` (persisting `testStatus` on the pool and updating `apps/server/tests/compatibility_corpus.rs` + `.grimoire/evidence/P5-176-route-cutover-matrix.md`), while provider connection & node row tests use existing `POST /api/providers/validate` (`{ connectionId }`) and `POST /api/provider-nodes/validate` (`{ nodeId }`).
2. **Outbound Proxy Selection & SSRF Policy:** Approved priority `connection.data.proxyUrl` -> `connection.data.proxyPoolId` -> first active `proxyPools` row (`isActive = 1`, if any) -> direct connection when none configured. `OutboundClient::validate_target` MUST run on BOTH the proxy URL and the upstream URL before `HTTP CONNECT` so proxies cannot bypass SSRF protections.
3. **Pricing & Cost Metering (`/api/pricing`):** Approved adding a built-in per-1M-token default rate table + SQLite `kv` (`pricing` scope) overrides, replacing hardcoded `cost: 0.0` in `execute_gateway_chat` / `stream_gateway_response`, and promoting `GET/PATCH/DELETE /api/pricing` from `DEFERRED_OUT_OF_CORE` to `NATIVE_VERIFIED` (plus a compact pricing rate panel in `/dashboard/usage` and updating `compatibility_corpus.rs` + `P5-176-route-cutover-matrix.md`).

## Tasks

### [x] T1. Row-Level Connection, Node & Proxy Pool Probes (`apps/server` & `frontend/web`)
- **Files:**
  - `apps/server/src/routes.rs`, `apps/server/src/api.rs`: add `PROXY_POOL_TEST` (`/api/proxy-pools/{id}/test`) route probing the pool's `proxyUrl` via SSRF validation + proxy tunnel/CONNECT check (with decrypted `password`/`username` if configured), persisting `testStatus` (`ok` / error note) and returning `{ valid, status, testStatus, proxyPool }`.
  - `frontend/web/src/lib/routes.ts`: add `proxyPoolTestById(id)` to `API_ROUTES`.
  - `frontend/web/src/features/providers/services/providers-api.ts`, `logic/providers.ts`, `ui/ProviderConnectionTable.svelte`, `ui/ProviderNodeTable.svelte`, `ui/ProvidersPage.svelte`: add **Test** button per connection and node row invoking `POST /api/providers/validate` (`{ connectionId }`) and `POST /api/provider-nodes/validate` (`{ nodeId }`).
  - `frontend/web/src/features/proxy-pools/services/proxy-pools-api.ts`, `logic/proxy-pools.ts`, `ui/ProxyPoolTable.svelte`, `ui/ProxyPoolsPage.svelte`: add **Test** button per proxy pool row invoking `POST /api/proxy-pools/{id}/test` and refreshing pool state.

### [x] T2. Streaming SSE & Multi-Turn Chat Playground (`frontend/web`)
- **Files:**
  - `frontend/web/src/features/dashboard/logic/chat-pure.ts`: add multi-turn `messages[]` builder (`buildChatCompletionRequest(model, history, prompt, systemPrompt, stream)`), incremental SSE frame/delta parser (`parseSseDeltaChunk` / `extractStreamDelta`), and `ChatTurn` types (pure TS, strip-types compatible).
  - `frontend/web/src/features/dashboard/logic/chat.ts`: add `sendGatewayChatStreamAction` reading `ReadableStream` (`text/event-stream`) from `API_ROUTES.dashboardChatCompletions` (`stream: true`) with CSRF token, 401 redirect handling, and safe fallback for JSON error bodies.
  - `frontend/web/src/features/dashboard/ui/DashboardChatPanel.svelte` & `DashboardChatPanel.css`: add `Stream response (SSE)` toggle, multi-turn conversation transcript, and `Clear chat` button while preserving `<nav class="chat-nav">`, `Try local chat`, `Sign out`, and `[role="status"]` for `production-auth.spec.ts`.

### [x] T3. SSRF-Safe Outbound HTTP CONNECT Proxy Tunneling (`apps/server`)
- **Files:**
  - `apps/server/src/outbound.rs`: add `OutboundProxyConfig` (`target: PinnedTarget`, optional `Proxy-Authorization` Basic header redacted in `Debug`); implement `connect_via_http_proxy` (pinned TCP + TLS if `https://` proxy, `CONNECT host:port HTTP/1.1` handshake, verify `2xx`, then TLS handshake if upstream is `https://` over tunnel, and `send_http1_raw`). Ensure upstream `PinnedTarget` is still SSRF-validated before opening the tunnel.
  - `apps/server/src/db.rs`: extend `ExecutionCandidate` with optional `proxy_url: Option<String>` and `proxy_auth: Option<(Option<String>, Option<String>)>` resolved with priority `connection.data.proxyUrl` -> `connection.data.proxyPoolId` -> first active `proxyPools` row (`open_sensitive_json_fields` for `password`, redacted in `ExecutionCandidate` `Debug`).
  - `apps/server/src/api.rs`: in `execute_gateway_chat`, validate resolved proxy URL via `state.outbound.validate_target`, attach `OutboundProxyConfig` to `OutboundRequest` / `execute_pinned_stream`, and ensure proxy credentials are never leaked in `requestDetails` or logs.

### [x] T4. Pricing Table, Real Cost Metering & `/api/pricing` (`apps/server` & `frontend/web`)
- **Files:**
  - `apps/server/src/db.rs`: add built-in default pricing rates (USD per 1M input/output tokens), SQLite `kv` (`scope = 'pricing'`) overrides (`list_pricing`, `patch_pricing`, `delete_pricing`), and `calculate_usage_cost(provider, model, prompt_tokens, completion_tokens)`.
  - `apps/server/src/routes.rs` & `apps/server/src/api.rs`: add `GET`/`PATCH`/`DELETE /api/pricing` (authenticated + CSRF on mutations) and compute real `cost` in `execute_gateway_chat` and `stream_gateway_response` instead of `0.0`.
  - `apps/server/tests/compatibility_corpus.rs` & `.grimoire/evidence/P5-176-route-cutover-matrix.md`: update `/api/pricing` and `/api/proxy-pools/[id]/test` dispositions from `DeferredOutOfCore` to `NativeVerified` (35 `NATIVE_VERIFIED` + 9 `INTENTIONAL_SECURITY_CHANGE` + 132 `DEFERRED_OUT_OF_CORE` = 176).
  - `frontend/web/src/lib/routes.ts`, `features/usage/*`: add `API_ROUTES.pricing`, pricing service/logic helpers, and compact rate viewer/editor card in `UsagePage.svelte`.

### [x] T5. Non-Blocking Hardening & Test Harness Cleanup (`apps/server` & `frontend/web/scripts`)
- **Files:**
  - `apps/server/src/storage.rs`: update `Value::Array` arm in `seal_preserving_sensitive_json_fields` to recurse via `seal_preserving_sensitive_json_fields(None, item, key)?` so array-nested objects reject orphaned `"[REDACTED]"`.
  - `frontend/web/scripts/production-auth-launcher.mjs`: add `{ recursive: true, force: true, maxRetries: 5, retryDelay: 100 }` to `rm(directory, ...)` in browser profile cleanup to eliminate macOS Chromium exit `ENOTEMPTY` races.

### [x] T6. Tests, Full Verification & Independent Review
- **Tests:**
  - Rust tests: array-nested `"[REDACTED]"` rejection in `storage.rs`; proxy pool `resolve_execution_candidates` + `Debug` redaction in `db.rs`; HTTP `CONNECT` proxy tunnel + SSRF block on proxy/upstream + `Proxy-Authorization` redaction in `outbound.rs`; `POST /api/proxy-pools/{id}/test` + `/api/pricing` + non-zero `cost` metering in `api.rs`.
  - Frontend unit tests (`frontend/web/tests/feature-logic.test.ts`): multi-turn request builder, SSE chunk/delta parser, pricing formatting/validation.
  - Playwright E2E (`frontend/web/tests/dashboard-management.spec.ts`): row-level `Test` button on connection/node/proxy pool, streaming toggle & multi-turn chat UI, and `/api/pricing` persistence on `/dashboard/usage`.
- **Verify (sequential):**
  - `cargo fmt --check`
  - `cargo test --workspace --offline --locked`
  - `cargo test --workspace --features server/e2e-fixture --offline --locked`
  - `npm --prefix frontend/web run test:unit`
  - `npm --prefix frontend/web run check && npm --prefix frontend/web run build`
  - `npm --prefix frontend/web run test:e2e && npm --prefix frontend/web run test:e2e:production-auth && npm --prefix frontend/web run test:e2e:dashboard` (`BypassSandbox: true`)
  - Independent `research` subagent review (`Verdict: APPROVED`)
