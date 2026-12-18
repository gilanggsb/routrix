<!-- plan
status: in-progress
phase: 1 of 1
-->
# Plan: Provider `/models` Import Endpoint & Model Test Spinner

_Run or resume: read `references/plan-execute.md`._

**Goal:** Enable the "Import from /models" button by implementing `GET /api/providers/{id}/models` in the Rust server, and show a loading spinner on the per-model test button while a test request is in flight.
**Branch:** feat/provider-models-import-and-test-spinner
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Reuse existing SSRF-guarded `OutboundClient`, connection/node URL resolution, and provider auth header conventions on the backend, and swap the `FlaskConical` icon for a `@lucide/svelte` spinner in `AvailableModelsCard.svelte` — minimal scope, matches existing architecture and `DESIGN.md`. Rejected: adding a frontend proxy or bypassing `OutboundClient` (violates SSRF boundary).
**Assumptions:** Size is Small (1 session, 3 tasks). Frontend `importProviderModelsAction` already consumes `{ models: [...] }` via `parseFetchedModelIds`, so no frontend import logic changes are needed. `DESIGN.md` already exists at repo root and defines all required tokens and reduced-motion rules.
**Out of scope:** Adding an import button on the Combos/Aliases page (`ModelsPage.svelte`); batch model testing (`/api/providers/{id}/test-models`); changing model alias storage semantics.
**Security:**
- SSRF via stored `baseUrl` / linked node `baseUrl` / `proxyUrl`: covered by T1 (`provider_models_import_enforces_auth_ssrf_and_parses_upstream_models`)
- Upstream API key leakage in error responses: covered by T1 (assert error response omits secret key)
- Unauthenticated access to decrypted connection credentials: covered by T1 (assert `401 Unauthorized` without session cookie)
**Created:** 2026-12-18 14:32 (+07:00)
**Updated:** 2026-12-18 14:46 (+07:00)

## Tasks

### [x] T1. Implement `GET /api/providers/{id}/models` with SSRF guard and integration tests

- Waits on: none
- Files:
  - `apps/server/src/routes.rs` (edit)
  - `apps/server/src/api.rs` (edit)
  - `apps/server/src/features/providers/mod.rs` (edit)
  - `apps/server/src/features/providers/models_handlers.rs` (new)
  - `apps/server/src/api_tests/provider_models_import_tests.rs` (new)
  - `apps/server/src/api_tests/mod.rs` (edit)
- Interface:
  - Route constant `routes::PROVIDER_MODELS_BY_ID = "/api/providers/{id}/models"` wired to `GET` in `provider_and_pool_routes()`.
  - Handler `providers_models_get_id_route(State<ProductionState>, HeaderMap, Path<String>) -> Response`: authenticates via `authenticate_production` + `clear_cookie_on_denied`, loads decrypted connection + linked `providerNode` + active proxy pools, resolves `baseUrl` (connection -> linked node -> built-in default), appends `/models` if not already ending with `/models`, validates target & optional proxy via `OutboundClient::validate_target`, sends `x-api-key` + `anthropic-version: 2023-06-01` for Claude/Anthropic-compatible or `Authorization: Bearer <key>` otherwise, executes via `execute_pinned`, parses `{ data } | { models } | { results } | [...]`, and returns `200 OK` `{ "models": [{ "id": "<model_id>" }, ...] }`.
- Test: `provider_models_import_enforces_auth_ssrf_and_parses_upstream_models`: asserts `401` unauthenticated, `404` missing connection, `400` SSRF target, `200` OpenAI `{ data }` (with & without trailing `/models`), `200` Claude (`x-api-key` + `anthropic-version` + linked node `baseUrl` fallback), `200` empty list, and `502` on upstream non-2xx or invalid JSON without leaking API key.
- Edge cases:
  - Unauthenticated request: `401 Unauthorized` (test: `provider_models_import_enforces_auth_ssrf_and_parses_upstream_models`)
  - Missing connection ID: `404 NotFound` (test: `provider_models_import_enforces_auth_ssrf_and_parses_upstream_models`)
  - Missing/unsafe/SSRF `baseUrl` or `proxyUrl`: `400 BadRequest` (test: `provider_models_import_enforces_auth_ssrf_and_parses_upstream_models`)
  - `baseUrl` already ends with `/models`: no `/models/models` duplication (test: `provider_models_import_enforces_auth_ssrf_and_parses_upstream_models`)
  - Upstream non-2xx or non-JSON body: `502 BadGateway`, API key never appears in body (test: `provider_models_import_enforces_auth_ssrf_and_parses_upstream_models`)
  - Upstream returns empty array: `200 OK` with `{"models": []}` (test: `provider_models_import_enforces_auth_ssrf_and_parses_upstream_models`)
- Verify: `cargo test --manifest-path apps/server/Cargo.toml provider_models_import` -> all tests in `provider_models_import_tests` pass.

### [x] T2. Update compatibility corpus and cutover matrix for `/api/providers/[id]/models`

- Waits on: T1
- Files:
  - `apps/server/tests/compatibility_corpus/manifest_providers_proxy.rs` (edit)
  - `apps/server/tests/compatibility_corpus.rs` (edit)
  - `.grimoire/evidence/P5-176-route-cutover-matrix.md` (edit)
- Interface: Promote `/api/providers/[id]/models` from `DeferredOutOfCore` to `NativeVerified`, updating expected disposition counts from `(36, 9, 132)` to `(37, 9, 131)` and keeping matrix parity.
- Test: `compatibility_corpus_covers_all_177_routes_without_omissions` (existing): asserts 177 routes, `(37, 9, 131)` counts, and matrix parity.
- Edge cases: none: manifest and matrix are static 1:1 tables validated by the corpus test.
- Verify: `cargo test --manifest-path apps/server/Cargo.toml --test compatibility_corpus` -> passes with 0 failures.

### [ ] T3. Show loading spinner on model test icon button in `AvailableModelsCard`

- Waits on: none
- Files:
  - `frontend/web/src/features/providers/ui/AvailableModelsCard.svelte` (edit)
  - `frontend/web/src/features/providers/ui/ProvidersPage.css` (edit)
- Interface: Following `DESIGN.md` tokens and reduced-motion rules, when `testingModel === row.fullModel`, render `<LoaderCircle size={14} class="rx-spin" aria-hidden="true" />` instead of `<FlaskConical size={14} />`, set `aria-busy={testingModel === row.fullModel}`, update `title`/`aria-label` to `Testing ${row.fullModel}...`, and disable test buttons while `busy || testingModel !== null || !activeConnection`. Define `@keyframes rx-spin` and `.rx-spin` in `ProvidersPage.css` with `@media (prefers-reduced-motion: reduce)` disabling animation.
- Test: `npm run check && npm run build` (and `npm run test:unit` in `frontend/web`): verifies Svelte/TypeScript types, `@lucide/svelte` icon export, and static bundle build. Visual check at 375px / 1440px noted as "not visually verified" if headless browser is not run.
- Edge cases:
  - Clicking another model's test icon while one test is in flight: disabled while `testingModel !== null`, preventing concurrent races.
  - `prefers-reduced-motion: reduce`: spinner icon remains visible as loading state without rotation animation.
  - Test resolves or rejects: `finally` clears `testingModel = null` and restores `FlaskConical` icon.
- Verify: `npm --prefix frontend/web run check && npm --prefix frontend/web run build` -> exits 0 with 0 errors.

## Review focus

- SSRF pinning and proxy validation on `/api/providers/{id}/models` (no unvalidated outbound URL): covered by T1
- Secret redaction on upstream failure responses: covered by T1
- Compatibility corpus disposition count `(37, 9, 131)` and matrix parity: covered by T2
- Reduced-motion and accessibility (`aria-busy`, `aria-label`) on model test spinner: covered by T3
