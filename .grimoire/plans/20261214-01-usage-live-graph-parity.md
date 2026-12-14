<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Usage Live Graph, `cachedTokens` Migration, & 9router-Style Layout

**Goal:** Bring 9router-style Usage overview layout (5 KPI cards including `CACHED TOKENS`, lightweight 60fps live provider topology graph, recent requests feed, and `Tokens | Requests | Cost` chart) to Routrix's Usage page with SQLite `cachedTokens` tracking and authenticated SSE updates.
**Branch:** `feat/usage-live-graph` (from `development` at `b0f3fa3`)
**Approach:**
1. Upgrade SQLite schema v2 → v3 (`usageHistory.cachedTokens`), extract cached prompt tokens across OpenAI/Responses/Claude translators, and keep v2 export bundles import-compatible.
2. Add lightweight in-memory in-flight request tracking and an authenticated SSE endpoint (`GET /api/usage/stream`) in `apps/server`.
3. Rebuild `UsagePage.svelte` around 9router's `Overview | Details` tabs with a custom GPU-friendly SVG `ProviderTopology.svelte` + `RecentRequestsFeed.svelte` (zero `<feTurbulence>` filters, zero new npm dependencies).
**Rejected:** Copying `@xyflow/react` (`@xyflow/svelte`) and animated `<feTurbulence>`/`<feDisplacementMap>` SVG filters, which add bundle/dependency overhead and CPU rasterization cost per frame on active edges.
**Assumptions:** Existing `migrate_inner` pre-migration backup (`pre-schema-v2.sqlite`) remains the safety net when upgrading from schema v2 to v3; `import_database` accepts both v2 (`cachedTokens` defaulting to `0`) and v3 `routrix-encrypted-export-v1` bundles.
**Out of scope:** Other dashboard pages (`DashboardShell`, Providers, Keys, Models, Proxy Pools, Chat, Settings), new npm/Cargo dependencies, and commits/push until verified.
**Security:** `GET /api/usage/stream` enforces `authenticate_production` (fail-closed `401`), clears denied cookies, emits only sanitized metadata (`provider`, `model`, `timestamp`, token counts, status), and never exposes prompt/response bodies, credentials, or upstream headers.
**Created:** 2026-12-14 09:13 WIB
**Updated:** 2026-12-14 09:17 WIB

## Tasks

### [x] T1. Schema v3 migration (`cachedTokens`), gateway extraction, & usage/export/import support

- Waits on: none
- Files: `apps/server/src/shared/db_core/{mod,migrations,usage_models}.rs`, `apps/server/src/features/gateway/{translate/,executor_io,streaming}.rs`, `apps/server/src/features/usage/{repo,breakdown_repo,handlers}.rs`, `apps/server/src/features/settings/{export_repo,import_repo,legacy_9router}.rs`, `apps/server/src/db_tests/`, `apps/server/src/api_tests/`
- Interface:
  - Bump `SCHEMA_VERSION` from `2` to `3`; fresh DBs create `usageHistory` with `cachedTokens INTEGER NOT NULL DEFAULT 0`, and upgrades from v2 inspect `PRAGMA table_info(usageHistory)` and run `ALTER TABLE usageHistory ADD COLUMN cachedTokens INTEGER NOT NULL DEFAULT 0` if missing inside the migration transaction (after existing `pre-schema-v2.sqlite` backup).
  - Extract cached tokens from OpenAI (`prompt_tokens_details.cached_tokens`), OpenAI Responses (`input_tokens_details.cached_tokens`), and Claude (`cache_read_input_tokens`) in both non-streaming and streaming paths; store in `usageHistory.cachedTokens` and `usageDaily`.
  - Expose `totalCachedTokens` in `/api/usage/stats`, `cachedTokens` in `/api/usage/history` and `/api/usage/breakdown`, and include `cachedTokens` in DB export/import while continuing to accept schema v2 export payloads (`cachedTokens` defaults to `0`).
- Edge cases: upgrading existing v2 DB preserves all rows and creates backup; re-running `migrate()` on v3 is idempotent; missing/negative/non-integer upstream cached token fields clamp/default safely to `0`; v2 and legacy 9router imports succeed without `cachedTokens`.
- Verify: `cargo fmt --check`, `cargo check --workspace --tests --offline --locked`, `cargo test --workspace --offline --locked`, `cargo test --workspace --features server/e2e-fixture --offline --locked`.

### [x] T2. Backend in-flight tracker & authenticated `/api/usage/stream` SSE

- Waits on: T1
- Files: `apps/server/src/routes.rs`, `apps/server/src/shared/http/state.rs`, `apps/server/src/features/gateway/executor.rs`, `apps/server/src/features/usage/{mod,handlers,repo}.rs`, `apps/server/src/api.rs`, `apps/server/src/api_tests/`
- Interface:
  - In-memory `UsageLiveState` on `ProductionState` tracking active in-flight attempts (`provider`, `model`, `startedAt`), `lastProvider`, `errorProvider`, and a `tokio::sync::broadcast` notification channel.
  - RAII guard in `executor.rs` (`run_candidate_loop`) that marks a provider attempt active on dispatch and clears/updates `lastProvider` or `errorProvider` on completion, error, or future cancellation/drop.
  - `GET /api/usage/stream`: authenticated SSE endpoint (`text/event-stream`, `Cache-Control: no-cache`), sends initial snapshot (`activeRequests`, `recentRequests`, `lastProvider`, `errorProvider`) + incremental updates + periodic keepalive comment (`: ping\n\n`).
- Edge cases: unauthenticated returns `401`; dropped/cancelled futures never leak stale `activeRequests`; lagged broadcast receivers resync from current snapshot; empty DB returns empty `recentRequests` cleanly.
- Verify: Rust tests for RAII guard, `401` unauthenticated `/api/usage/stream`, and sanitized SSE payload.

### [x] T3. Frontend 9router-style Usage layout, 5 KPI cards, lightweight SVG `ProviderTopology`, & `RecentRequestsFeed`

- Waits on: T1, T2
- Files: `frontend/web/src/lib/{routes,api-client}.ts`, `frontend/web/src/features/usage/services/usage-api.ts`, `frontend/web/src/features/usage/logic/`, `frontend/web/src/features/usage/ui/{UsagePage.svelte,UsagePage.css,ProviderTopology.svelte,RecentRequestsFeed.svelte,UsageStatsCards.svelte}`
- Interface:
  - `UsagePage.svelte`: 9router-style `Overview | Details` tabs + right-aligned period pills (`Today`, `24h`, `7D`, `30D`, `60D`, `All`); `Overview` shows 5 KPI cards (`Total Requests`, `Total Input Tokens`, `Cached Tokens`, `Output Tokens`, `Est. Cost`) -> 2-column split (`ProviderTopology` + `RecentRequestsFeed`) -> `Tokens | Requests | Cost` chart + breakdown; `Details` shows `RequestDetailsPanel` + `PricingRatesCard` + `UsageHistoryTable`.
  - `ProviderTopology.svelte`: custom lightweight SVG hub (`Routrix` + active badge) and radial/ellipse provider nodes from `/api/providers` & `/api/provider-nodes`, `+`/`-`/`fit` pan-zoom controls, edge states (`active` animated particles without `<feTurbulence>`, `last` amber, `error` red, `idle` dim), `0` animation loops when idle, and a 60s frontend active safety cap.
  - `RecentRequestsFeed.svelte`: compact scrollable list (`status` dot, `model`, `In / Out` tokens, `TimeAgo` 1s ticker isolated to the feed).
  - `EventSource('/api/usage/stream')` subscription in `usage-api.ts` / `UsagePage.svelte` with clean teardown on unmount and fallback to REST snapshot when stream is unavailable.
- Edge cases: `0` connected providers shows empty state; `1..N` providers scale ellipse radius cleanly without overlapping; mobile/narrow viewport stacks topology above feed; SSE error/disconnect does not break REST `stats`/`breakdown`/`details`; no `<feTurbulence>` filters.
- Verify: `npm --prefix frontend/web run check`, `npm --prefix frontend/web run build`, `npm --prefix frontend/web run test:unit`, Usage Playwright fixture tests.

### [x] T4. Integration verification & independent review

- Waits on: T1, T2, T3
- Verify: All Rust default + `e2e-fixture` tests, frontend `check`/`build`/`test:unit`, Playwright fixture + live usage smoke (`node frontend/web/scripts/run-live-usage-smoke.mjs`), and independent diff review.

## Review focus

- Safe v2 → v3 SQLite migration with backup + v2 export backward compatibility in `import_repo.rs`: T1.
- RAII cleanup of in-flight tracker on cancel/error/panic in `executor.rs` and fail-closed `401` on `/api/usage/stream`: T2.
- Zero `<feTurbulence>` filters, zero idle animation timers, isolated `TimeAgo` ticks, and responsive mobile stacking: T3.
