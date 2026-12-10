<!-- plan
status: done
phase: 1 of 1
-->
# Plan: P9 Core Production Polish, Secret-Preserving Updates & Live Chat Playground

**Goal:** Seal `proxyPools.data` sensitive fields at CRUD write time, preserve existing encrypted secrets (`apiKey`, `password`, tokens) when `PUT /api/providers/{id}` or `PUT /api/proxy-pools/{id}` omits them, expose an interactive Gateway Chat Playground inside `/dashboard/chat` while keeping the `Try local chat` E2E contract intact, and modernize `LoginForm.svelte` to Svelte 5 runes.
**Branch:** feat/initial-skeleton
**Previous phase:** `.grimoire/plans/20261210-05-extract-feature-logic.md` (`done`, committed at `ae3c75f`)
**Out of scope:** Deferred legacy non-core endpoints (`134 DEFERRED_OUT_OF_CORE` routes in `.grimoire/evidence/P5-176-route-cutover-matrix.md`: host CLI editors, OAuth browser flows, pxpipe, headroom, tunnel, MCP, TTS/media, OIDC/SAML).

## Open approval gates before execution

1. **Secret-preserving merge semantics on `PUT` updates:** Confirm that when `PUT /api/providers/{id}` or `PUT /api/proxy-pools/{id}` omits a sensitive field from `data` (e.g., operator edits `baseUrl`/`priority`/`isActive`/`testStatus` in the UI without re-entering `apiKey`/`password`), the server preserves the already-stored sealed secret field from SQLite rather than wiping it; sending a new non-empty secret replaces and seals it cleanly.
2. **At-rest sealing of `proxyPools.data` on write:** Confirm updating `Database::upsert_proxy_pool` to accept `&dyn ExternalKeyProvider` and call `seal_sensitive_json_fields(&mut data, &active_key)` before writing SQLite (closing the remaining plaintext gap between CRUD save and export/rotation).
3. **`/dashboard/chat` Interactive Playground + `Try local chat` preservation:** Confirm expanding `DashboardChatPanel.svelte` with a prompt + model/alias/combo selector wired to `POST /api/dashboard/chat/completions` (`messages: [...]`), while retaining the existing `Try local chat` button (`{ requireLogin: true, modelAlias: 'production-local' }`) and status messages required by `production-auth.spec.ts`.
4. **`LoginForm.svelte` Svelte 5 consistency:** Confirm migrating `LoginForm.svelte` from Svelte 4 (`on:submit|preventDefault`) to Svelte 5 (`$state`, `onsubmit`), preserving `#password`, `Sign in`, status copy, and capture-and-clear behavior verified by `production-auth.spec.ts`.

## Tasks

### [x] T1. At-Rest Secret Sealing & Secret-Preserving `PUT` Updates (`apps/server`)
- **Waits on:** Gates #1, #2
- **Files:**
  - `apps/server/src/storage.rs` (edit: expose helper to merge missing sensitive keys from an existing sealed JSON object without decrypting or exposing secrets to callers, e.g. `preserve_missing_sensitive_json_fields(existing: &Value, next: &mut Value)` or equivalent helper handling already-sealed `rtxe:...` strings vs newly supplied plaintext strings so double-encryption cannot occur!)
  - `apps/server/src/db.rs` (edit: add `get_provider_connection_raw_data(&self, id)` / `get_proxy_pool_raw_data(&self, id)` internal helpers; update `upsert_proxy_pool(&self, key_provider: &dyn ExternalKeyProvider, input: &ProxyPoolInput)` to call `seal_sensitive_json_fields`; update all `upsert_proxy_pool` callers across `db.rs`, `api.rs`, and tests)
  - `apps/server/src/api.rs` (edit: in `upsert_provider_connection_request` and `upsert_proxy_pool_request`, when `path_id.is_some()` load raw sealed `data` first, preserve omitted sensitive fields alongside newly sealed fields, validate SSRF URLs on final merged `data`, and never expose unredacted secrets in API responses)
- **Security & Edge Cases:**
  - Never double-seal an already-sealed `rtxe:...` value retained from existing DB row; only newly supplied plaintext secret strings get sealed with `active_key` (or preserve sealed ciphertext + re-seal only changed/plaintext fields).
  - Verify `providerConnections` decryption + `outbound` use path still opens preserved `apiKey` cleanly after a partial non-secret `PUT`.
  - Verify SSRF validation runs on the merged `data` object before DB write, preventing URL smuggling via update.
  - Verify `GET /api/providers*` and `GET /api/proxy-pools*` continue redacting every sensitive field (`[REDACTED]` or omitted metadata).
- **Tests:**
  - Rust unit/integration tests in `apps/server/src/db.rs` and `apps/server/src/api.rs`:
    - `upsert_proxy_pool` seals `data.password` in SQLite immediately on `POST` and `PUT`.
    - `PUT /api/providers/{id}` without `data.apiKey` updates `baseUrl`/`priority`/`isActive` while retaining decryptable existing `apiKey` (never overwritten, never double-sealed, still redacted on HTTP `GET`/`PUT` response).
    - `PUT /api/proxy-pools/{id}` without `data.password` updates `proxyUrl`/`testStatus`/`isActive` while preserving existing sealed `password` in DB.
    - `PUT` with a new non-empty `apiKey` / `password` replaces and re-seals with `active_key`.
- **Verify:** `cargo fmt --check && cargo test --workspace --offline --locked && cargo test --workspace --features server/e2e-fixture --offline --locked`

### [x] T2. Interactive `/dashboard/chat` Playground & Svelte 5 `LoginForm` (`frontend/web/src`)
- **Waits on:** Gates #3, #4
- **Files:**
  - `frontend/web/src/features/dashboard/logic/chat-pure.ts` (new: pure request builder `buildChatCompletionRequest(model, prompt, systemPrompt?)`, response content/usage/error extractor `extractChatResponse(body)`, model option builder `collectSelectableModels(aliases, combos)`)
  - `frontend/web/src/features/dashboard/logic/chat.ts` (new: `sendGatewayChatAction` using `authenticatedMutation('/api/dashboard/chat/completions', 'POST', ...)` + `loadChatModels()` reading `/api/models` & `/api/combos` via existing `fetchModelsAndCombos`)
  - `frontend/web/src/features/dashboard/ui/DashboardChatPanel.svelte` & `DashboardChatPanel.css` (edit: add interactive model selector/custom model input, optional system prompt + user message form, assistant reply & token usage output panel, while preserving existing `<nav>`, `Try local chat` button, `Sign out` button, and `[role="status"]` state machine for `production-auth.spec.ts`)
  - `frontend/web/src/features/auth/ui/LoginForm.svelte` (edit: convert to Svelte 5 `$state` + `onsubmit` preserving exact capture-and-clear `password = ''` before `await`, DOM `#password`, `Sign in`, and status copy)
- **Edge Cases:**
  - Submitting empty/whitespace chat prompt validates client-side without calling server.
  - Chat request errors (`400`/`401`/`502`/`503`) handle expired sessions (`window.location.replace('/dashboard/login')` on 401) and display clear gateway error text without crashing on non-JSON bodies.
  - `Try local chat` continues sending `{ requireLogin: true, modelAlias: 'production-local' }` and transitioning `[role="status"]` to `Chat unavailable. No provider was contacted.` when unconfigured.
- **Verify:** `npm --prefix frontend/web run check && npm --prefix frontend/web run build`

### [x] T3. Unit Tests, Playwright Persistence E2E & Independent Review
- **Waits on:** T1, T2
- **Files:**
  - `frontend/web/tests/feature-logic.test.ts` (edit: add unit tests for `chat-pure.ts` — `buildChatCompletionRequest`, `extractChatResponse` across OpenAI choice payloads & error/empty fallbacks, `collectSelectableModels`)
  - `frontend/web/tests/dashboard-management.spec.ts` (edit: add Playwright assertions verifying editing an existing provider connection and proxy pool without re-entering `apiKey`/`password` succeeds and preserves working redacted state, plus verifying interactive `/dashboard/chat` renders and handles unconfigured/error feedback cleanly without regressing `production-auth.spec.ts`)
  - `.grimoire/plans/20261210-06-core-production-polish-and-chat-playground.md`, `.grimoire/plans/20261210-05-extract-feature-logic.md`, `.grimoire/progress.md`
- **Verify (sequential, clean):**
  - `cargo fmt --check`
  - `cargo test --workspace --offline --locked`
  - `cargo test --workspace --features server/e2e-fixture --offline --locked`
  - `npm --prefix frontend/web run test:unit`
  - `npm --prefix frontend/web run check && npm --prefix frontend/web run build`
  - `npm --prefix frontend/web run test:e2e && npm --prefix frontend/web run test:e2e:production-auth && npm --prefix frontend/web run test:e2e:dashboard` (sequential, `BypassSandbox: true`)
  - Independent `research` subagent review (`Verdict: APPROVED`)
