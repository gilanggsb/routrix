<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Providers page revamp + custom headers + environment store

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`. `Read first` paths are in that skill._

**Goal:** Make the Providers page easier to scan and edit, and let each connection send custom upstream headers; sensitive values come from an encrypted Environment store managed on the same page.
**Branch:** feat/providers-revamp-headers
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Env store in UI (user choice 1). New SQLite table `providerEnvVars` (name unique, value sealed with `rtxe:`). Connection `data.headers = [{name, value}]`; a value is either a literal or a reference `{{VAR_NAME}}`. One shared resolver merges headers in all 3 upstream paths. Rejected: OS env var (`env:NAME`) (user chose UI store); storing secret headers inline (current sealing matches exact field names only, so custom names leak).
**Assumptions:**
- Header names that look sensitive (reuse `sanitize.rs` substring rule: token, secret, password, api-key, authorization, cookie) must use `{{VAR}}`; a literal value is rejected with 400.
- Reserved headers cannot be overridden: `Authorization`, `x-api-key`, `anthropic-version`, `Host`, `Content-Length`, `Content-Type`, `Transfer-Encoding`. Rejected with 400.
- Env var name: `^[A-Z][A-Z0-9_]{0,63}$`. Value max 4 KiB. Max 20 headers per connection.
- Env var value is write-only: API returns name, updatedAt, usedBy (connection ids), never the value.
- Env create/update/delete is a guarded write (reauth password), same as moving a secret.
- Deleting an env var that is referenced returns 409 with the connection names.
- A missing env var at request time fails the request with a clear error (no silent empty header).
- Page layout: top tabs `Providers | Nodes | Environment`. Connection form split into sections Basics / Endpoint / Auth / Headers (Headers collapsed by default). Catalog gets search + filter (All / Connected / Free / API key) and cards show connection count and status.
**UI decisions (mockup v16, 2026-12-28):**
- Page tabs `Providers | Nodes | Environment` (state in `?tab=`).
- Providers tab: one list, aligned columns (icon, name + host, connections count, status badge only on problem, models count); "Add a provider" tile grid with provider icons; custom node tile dashed.
- Detail: header with icon, name, provider prefix button (`openai/`, editable), Add connection. Connections table: order number, name + URL, meta (headers/proxy), status dot (Healthy / error text / Paused), toggle, Test, ⋯ menu (Edit, Move up/down, Delete).
- Models panel: toolbar (search, Test all, Import, Add ID); left filter column (Family with counts, "Can do" multi-select capabilities) same height as list; rows: model ID, capability icons (Chat, Reasoning, Vision, Audio, Embedding; many per model), last test result, icon buttons Test + Remove. Test all: full-width progress bar, per-row Queued/Testing/Passed/Failed, Stop. Import: inline list of new models with checkboxes.
- Add connection: right drawer, 2 steps (pick provider with search + tiles + OpenAI/Anthropic compatible; then details: prefix, name, order, API key, Advanced = base URL/proxy/headers, Run test).
- Edit connection: right drawer; headers as key/value block, secret header = env var picker; "Check before saving" box with Run test.
- Model prefix is per provider (user choice 1): shared by all connections of a provider; read-only in the connection form, edited on the detail page.
- Detail header (2026-12-29, option B): breadcrumb `‹ Providers / <name>`; header card with icon, name + prefix chip, meta line (type · capability); actions: Enabled toggle, Test node (nodes only), Add connection (primary), ⋯ (Edit node, divider, Delete node in red; hidden for built-in providers with no items); summary strip: Base URL (truncated, full in title, copy), Connections (count + healthy chip), Models count, Last test (Passed/Failed · code/Not tested). Strip is 2x2 on mobile.
**Open:** source for model family and capabilities (provider metadata vs. ID-prefix rules) and storage of per-model last test result: settle in T7 spec.
**Out of scope:** env vars for fields other than headers (apiKey stays as is); per-request header override from clients; import/export of env vars.
**Security:**
- Secret header values stored in plain text: covered by T1 (sealing) and T2 (literal rejection).
- Secret leaks to frontend or logs: covered by T1 (write-only API), T2 (resolved values redacted in request logs, stripped on redirect via `strip_sensitive_headers`).
- Header injection (CRLF, invalid names): covered by T2 (validation; `request_builder.rs:43-61` as last guard).
- Secret exfiltration by pointing a connection with `{{VAR}}` headers at a new origin: covered by T2 (extend `update_moves_secret` to header refs, needs reauth).
**Created:** 2026-12-28 (local)
**Updated:** 2026-12-28 (local), after mockup review

## Tasks

### [ ] T1. Backend environment store

- CODER: native
- Waits on: none
- Read first: references/code-rules.md
- Files: apps/server/src/shared/db_core/migrations.rs (edit), apps/server/src/shared/db_core/models.rs (edit), apps/server/src/features/providers/env_vars.rs (new), apps/server/src/routes.rs (edit), apps/server/src/api.rs (edit), apps/server/src/api_tests/provider_env_tests.rs (new)
- Interface: `GET /api/provider-env` -> `[{name, updatedAt, usedBy:[{id,name}]}]`; `POST /api/provider-env {name, value}`; `PUT /api/provider-env/{name} {value}`; `DELETE /api/provider-env/{name}`; writes need reauth header. `fn resolve_env_var(db, name) -> Result<String>` (unseals).
- Test: create_then_list_never_returns_value; value stored with `rtxe:` prefix; delete_in_use_returns_409; invalid_name_400; write_without_reauth_401.
- Edge cases: duplicate name: 409; value over 4 KiB: 400; empty value: 400.
- Verify: `cargo test -p <server crate> provider_env` -> all pass

### [ ] T2. Backend custom headers on connections

- CODER: native
- Waits on: T1
- Read first: references/code-rules.md
- Files: apps/server/src/features/providers/custom_headers.rs (new), apps/server/src/features/providers/handlers.rs (edit), apps/server/src/features/providers/credential_destination.rs (edit), apps/server/src/features/gateway/executor_io/upstream.rs (edit), apps/server/src/features/providers/models_handlers.rs (edit), apps/server/src/features/providers/validate_handlers.rs (edit), apps/server/src/shared/db_core/sanitize.rs (edit)
- Interface: `fn validate_headers(&Value) -> Result<()>`; `fn resolve_headers(db, &Value) -> Result<Vec<(String,String)>>` used by gateway, models fetch, validate (draft and stored).
- Test: literal_sensitive_header_rejected; reserved_header_rejected; crlf_rejected; ref_resolves_on_gateway_request (mock upstream sees header); missing_var_fails_request; moving_origin_with_ref_needs_reauth; resolved_value_redacted_in_log.
- Edge cases: no `headers` key (old rows): behaves as today; duplicate header names: 400; `{{VAR}}` mixed with text (`Bearer {{X}}`): allowed, resolved inline.
- Verify: `cargo test -p <server crate>` -> all pass

### [ ] T3. Frontend Environment tab

- CODER: native
- Waits on: T1
- Read first: references/code-rules.md, references/ui-design-rules.md
- Files: frontend/web/src/lib/routes.ts (edit), frontend/web/src/features/providers/services/env-api.ts (new), frontend/web/src/features/providers/state/providers-state.svelte.ts (edit), frontend/web/src/features/providers/ui/EnvironmentView.svelte (new), frontend/web/src/features/providers/ui/EnvVarForm.svelte (new), frontend/web/src/features/providers/ui/ProvidersPage.svelte (edit: tabs via `?tab=`)
- Interface: list with name, "used by N", updated time, Edit (set new value) and Delete; value input is password type, hint "Stored encrypted, never shown again."
- Test: unit for name validation; component states loading / empty / error.
- Edge cases: delete in use: show 409 names in StatusBanner; empty list: empty state with "Add variable".
- Verify: `npm run check && npm test` in frontend/web -> pass

### [ ] T4. Frontend headers editor in connection form

- CODER: native
- Waits on: T2, T3
- Read first: references/code-rules.md, references/ui-design-rules.md
- Files: frontend/web/src/features/providers/ui/HeadersEditor.svelte (new), frontend/web/src/features/providers/ui/ProviderConnectionForm.svelte (edit), frontend/web/src/features/providers/logic/providers-pure.ts (edit)
- Interface: rows of name + value; value field offers env var picker (`{{VAR}}`); when name looks sensitive, literal input is disabled and picker is required; add/remove row; collapsible "Headers" section.
- Test: buildConnectionPayload includes headers; sensitive name forces ref (unit).
- Edge cases: env store empty: link "Create variable" to Environment tab; 20-row cap.
- Verify: `npm run check && npm test` -> pass

### [ ] T5. Revamp catalog, detail, and form layout

- CODER: native
- Waits on: T4 (and mockup decision)
- Read first: references/ui-design-rules.md
- Files: ProvidersCatalogView.svelte, ProviderDetailView.svelte, ConnectionRow.svelte, ProviderConnectionForm.svelte, ProviderNodeForm.svelte (edit)
- Interface: catalog search + filter chips, cards with connection count/status; detail header with summary + primary action; ConnectionRow shows headers count badge; form in sections.
- Test: existing e2e still pass.
- Edge cases: long provider names truncate; 375 px layout stacks; zero connections empty state.
- Verify: render at 375 px and 1440 px (or state "not visually verified")

### [ ] T7. Models panel: capabilities, Test all, per-model test result, provider prefix

- CODER: native
- Waits on: T5
- Read first: references/code-rules.md, references/ui-design-rules.md
- Files: backend models handlers + storage (edit), frontend AvailableModelsCard.svelte (replace with ModelsPanel.svelte), providers-state (edit)
- Interface: model record gains `capabilities: string[]`, `family`, `lastTest {ok, at, error}`; `POST /api/providers/{id}/models/test-all` (or client loop with concurrency 3); provider-level `prefix` read/update.
- Test: capability filter is AND; Test all stops on Stop; prefix change validates uniqueness across providers.
- Edge cases: unknown capabilities: show Chat only; prefix collision: 409; 0 models: empty state with Import.
- Verify: `npm run check && npm test`, `cargo test` -> pass

### [ ] T6. E2E tests and DESIGN.md

- CODER: native
- Waits on: T7
- Read first: references/ui-design-template.md
- Files: frontend/web/tests/providers-env-headers.spec.ts (new), frontend/web/tests/dashboard-management.spec.ts (edit selectors if needed), DESIGN.md (edit: tabs, key-value editor pattern)
- Test: create env var -> add header with ref -> save -> value never visible in DOM or API response.
- Verify: `npx playwright test` -> pass

## Review focus

- Secret value reaching frontend, logs, or a new origin: covered by T1, T2
- One of the 3 upstream paths missing the headers merge: covered by T2
