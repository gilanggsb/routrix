<!-- plan
status: done
phase: 2 of 2
-->
# Plan: `/dashboard/providers` Grid → Detail UI & Available Models Auto-Import

**Branch:** `refactor/ui`
**Scope Constraint:** Keep existing `--rx-*` dark navy theme (`app.css`, `DashboardShell.css`) untouched; keep `apps/server/` untouched while backend refactor is in progress (Phase 2 frontend-only, with clear backend contract ready for wiring).
**Created:** 2026-12-11 16:18 (WIB)
**Updated:** 2026-12-11 16:33 (WIB)

---

## Phase 1: Grid Card → Detail Refactor (Completed)
- [x] **P1.1**: Add `buildProviderCatalog`, `summarizeProviderStats`, `filterProviderCards`, and `BUILTIN_PROVIDER_DEFS` in `frontend/web/src/features/providers/logic/providers-pure.ts`, plus `toggleConnectionActiveAction` / `toggleProviderActiveAction` in `providers.ts`.
- [x] **P1.2**: Refactor `ProvidersPage.svelte` to Grid (`Custom Providers` + `Core Providers` + `SsrfTargetValidator`) and `?provider=<id>` Detail view (`ProviderDetailView.svelte`, `ProviderCard.svelte`, `ConnectionRow.svelte`, `ProviderModal.svelte`, `PillToggle.svelte`) compatible with `adapter-static` (`prerender = true`, `strict = true`).
- [x] **P1.3**: Update `feature-logic.test.ts` (21/21 pass) and `dashboard-management.spec.ts` (Chromium E2E pass), plus `svelte-check` (0 errors) and `vite build`.

---

## Phase 2: Provider Detail Card Layout + Available Models & `/models` Import (Completed — Frontend-Only)

### Goal
Match the `9router` Provider Detail layout (`/dashboard/providers?provider=<id>`) while preserving `routrix`'s `--rx-*` theme and avoiding changes to `apps/server/` during the ongoing backend refactor.

### Architecture & Backend Contract
1. **Works immediately with existing `apps/server/` endpoints:**
   - **Details & Connections:** `GET/POST/PUT/DELETE /api/providers`, `/api/provider-nodes`, `/api/providers/validate`, `/api/provider-nodes/validate`.
   - **Models List, Add, Delete:** `GET /api/models`, `PUT /api/models`, `DELETE /api/models/alias` (map `<prefixOrProvider>/<modelId>` cleanly and display existing aliases/custom models matching the provider/prefix).
   - **Model Test (flask action):** `POST /api/dashboard/chat/completions` with `{ model: "<prefixOrProvider>/<modelId>", messages: [{ role: "user", content: "ping" }], max_tokens: 1, stream: false }`.
2. **Backend-dependent endpoint (deferred until backend refactor completes):**
   - `GET /api/providers/{id}/models` (SSRF-pinned upstream `<baseUrl>/models` fetch using decrypted API key in `apps/server/`).
   - `GET/POST/DELETE /api/models/custom` (dedicated per-provider custom models CRUD in `kv` scope `custom_models`).
   - Frontend wires **`Import from /models`** to `GET /api/providers/{id}/models` with graceful fallback notice when the endpoint returns `404`/`405`/`501`.

### Tasks
- [x] **T1 — Node Prefix & Pure Model Helpers (`providers-pure.ts`, `ProviderNodeForm.svelte`)**
  - Add optional `prefix` field to `NodeDraft` / `ProviderNodeForm.svelte` (`#node-prefix`) so compatible nodes can configure routing prefix (e.g. `weize`) directly in UI.
  - Add pure helpers: `resolveProviderModelPrefix(card)`, `extractProviderModelRows(card, aliases, availableModels)`, `parseFetchedModelIds(payload)`, `findNewImportedModelIds(existingRows, fetchedIds, prefix)`.
- [x] **T2 — API Services & Actions (`routes.ts`, `providers-api.ts`, `providers.ts`)**
  - Add `API_ROUTES.providerModelsById(id)` (`/api/providers/{id}/models`) and use `API_ROUTES.dashboardChatCompletions` (`/api/dashboard/chat/completions`) for model tests.
  - Add `fetchProviderUpstreamModels(connectionId)` with graceful `404`/`405`/`501` handling, `testAllConnectionsAction`, `addProviderModelAction`, `deleteProviderModelAction`, `importProviderModelsAction`, and `testProviderModelAction`.
- [x] **T3 — Detail Layout & `AvailableModelsCard.svelte`**
  - Update `ProviderDetailView.svelte` to 3-card layout matching the `9router` reference:
    1. **Card 1 (`<Type> Details`):** type + `baseUrl` summary on left; `+ Add Connection`, `Test Node`, `Edit`, `Delete` on right.
    2. **Card 2 (`Connections`):** header with `Test One-by-One` button + vertical `ConnectionRow` list.
    3. **Card 3 (`Available Models`):** `Model ID` input + `+ Add` + `Import from /models` button, plus model rows showing `modelId`, full `<prefix>/<modelId>` code badge, `Copy`, `Test` (status icon), and `Delete`.
- [x] **T4 — Tests & Verification**
  - Add unit tests for prefix resolution, model row filtering, and import deduplication in `frontend/web/tests/feature-logic.test.ts`.
  - Update `frontend/web/tests/dashboard-management.spec.ts` to cover Provider Detail 3-card layout, node prefix badge, and manual model add/delete.
  - Run `npm --prefix frontend/web run check`, `npm --prefix frontend/web run test:unit`, `npm --prefix frontend/web run build`, and `npm --prefix frontend/web run test:e2e:dashboard`.
