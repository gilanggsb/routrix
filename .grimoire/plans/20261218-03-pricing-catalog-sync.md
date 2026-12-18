<!-- plan
status: in-progress
phase: 1 of 1
-->
# Plan: 9router-Parity Pricing Engine, `models.dev` Catalog Sync & Settings Controls

_Run or resume: read `references/plan-execute.md`._

**Goal:** Resolve accurate USD usage costs across all providers and models (including historical `$0.00` rows) via a 9router-parity pricing engine, slim `models.dev` catalog sync in SQLite `kv`, and configurable resync controls on the Settings page.
**Branch:** feat/pricing-catalog-sync
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Static 9router pricing parity + `cached_tokens` math + slim `models.dev` background/manual sync in SQLite `kv` + idempotent zero-cost backfill + Settings UI controls - keeps pricing accurate across new vendors while staying fast, offline-safe, and user-configurable. Rejected: static-only without sync (misses new model families without code updates); separate JSON file cache (duplicates atomic-write and permission handling outside SQLite).
**Assumptions:** Catalog URL is fixed to `https://models.dev/api.json` (no user-supplied URL) to avoid SSRF exposure; `kv` scope `pricing_catalog` is excluded from database export bundles to preserve backup size limits while user overrides (`pricing`) and sync settings remain exported; existing `/api/pricing` `{input, output}` contract stays backward-compatible with optional `cached` rate; UI card follows existing `DESIGN.md` tokens and `SettingsConfigCard` patterns.
**Out of scope:** Per-model custom pricing table UI on the Usage page; live upstream provider billing API integration; multi-currency display.
**Security:** Fixed-host outbound fetch & response-size cap (16 MiB, 30s timeout, sanitized error messages): covered by T2 and T3; authenticated + CSRF-protected `POST /api/pricing/sync`: covered by T3.
**Created:** 2026-12-18 15:22 (WIB)
**Updated:** 2026-12-18 15:27 (WIB)

## Tasks

### [x] T1. 9router-parity pricing engine and `cached_tokens` cost calculation

- Waits on: none
- Files: `apps/server/src/shared/db_core/routing_models.rs` (edit), `apps/server/src/features/usage/pricing_catalog.rs` (new), `apps/server/src/features/usage/pricing.rs` (edit), `apps/server/src/features/usage/mod.rs` (edit), `apps/server/src/features/gateway/executor_io.rs` (edit), `apps/server/src/features/gateway/streaming.rs` (edit), `apps/server/src/db_tests/proxy_pricing_tests.rs` (edit)
- Interface: `PricingRate { input, output, cached: Option<f64> }`; `Database::calculate_usage_cost(&self, provider: &str, model: &str, prompt_tokens: i64, completion_tokens: i64, cached_tokens: i64) -> Result<f64, DbError>`; resolution order: user overrides (`kv` `pricing`) -> `PROVIDER_PRICING` -> `FREE_MODEL_NAMESPACES` (`cline-free/`) -> synced catalog (`kv` `pricing_catalog`) -> canonical `MODEL_PRICING` (strip vendor prefix `vendor/model` -> `model`) -> glob `PATTERN_PRICING` -> `0.0`.
- Test: `pricing_overrides_cost_calculation_and_candidate_proxy_resolution` and `pricing_resolution_parity_cached_tokens_and_patterns`: asserts custom provider IDs (`openai-compatible-...`, `anthropic`), vendor-prefixed models (`google/gemini-2.5-pro`), free namespaces (`cline-free/...` -> `0.0`), glob patterns, user override precedence, and cache-inclusive `prompt_tokens - cached_tokens` math.
- Edge cases:
  - Empty/whitespace model or negative tokens: returns `0.0` without panic (test: `pricing_resolution_parity_cached_tokens_and_patterns`)
  - `cached_tokens > prompt_tokens`: clamps `non_cached_input` to `0` (test: `pricing_resolution_parity_cached_tokens_and_patterns`)
  - Existing `/api/pricing` JSON without `cached` field: parses cleanly with `cached: None` (test: `pricing_overrides_cost_calculation_and_candidate_proxy_resolution`)
- Verify: `cargo test -p server pricing --offline --locked` -> all pricing DB and API tests pass.

### [x] T2. Slim `models.dev` catalog syncer, SQLite `kv` cache, export exclusion, and zero-cost backfill

- Waits on: T1
- Files: `apps/server/src/features/usage/catalog_sync.rs` (new), `apps/server/src/features/usage/repo.rs` (edit), `apps/server/src/features/usage/mod.rs` (edit), `apps/server/src/features/settings/export_repo.rs` (edit), `apps/server/src/db_tests/proxy_pricing_tests.rs` (edit)
- Interface: `parse_models_dev_catalog(raw: &[u8]) -> Result<BTreeMap<String, PricingRate>, CatalogSyncError>`; `Database::save_pricing_catalog(&self, rates, meta)` / `load_pricing_catalog_status(&self)`; `Database::backfill_zero_usage_costs(&self) -> Result<usize, DbError>` (updates `usageHistory` rows where `cost = 0.0` and rebuilds `usageDaily` cost rollups); `export_kv` skips `scope = 'pricing_catalog'`.
- Test: `catalog_sync_slim_store_export_exclusion_and_zero_cost_backfill`: asserts slim parsing from synthetic `models.dev` JSON, `pricing_catalog` excluded from `export_database`, idempotent zero-cost backfill updates `usageHistory.cost` and `usageDaily` without altering non-zero rows.
- Edge cases:
  - Malformed JSON or non-finite/negative upstream rates: skipped or rejected without corrupting existing cache (test: `catalog_sync_slim_store_export_exclusion_and_zero_cost_backfill`)
  - Re-running backfill twice: second run updates `0` rows and preserves totals (test: `catalog_sync_slim_store_export_exclusion_and_zero_cost_backfill`)
- Verify: `cargo test -p server catalog_sync --offline --locked` -> all catalog sync and backfill tests pass.

### [ ] T3. Pricing sync HTTP endpoints, settings validation, and background scheduler

- Waits on: T2
- Files: `apps/server/src/routes.rs` (edit), `apps/server/src/api.rs` (edit), `apps/server/src/shared/http/state.rs` (edit), `apps/server/src/features/usage/handlers.rs` (edit), `apps/server/src/features/usage/catalog_sync.rs` (edit), `apps/server/src/features/settings/repo.rs` (edit), `apps/server/src/main.rs` (edit), `apps/server/src/api_tests/proxy_pricing_tests.rs` (edit)
- Interface: `GET /api/pricing/sync` (authenticated) returns `{ enabled, intervalHours, lastSyncedAt, modelCount, lastError, running }`; `POST /api/pricing/sync` (authenticated + CSRF) runs single-flight `models.dev` fetch (`If-None-Match` ETag, 30s timeout, 16 MiB cap, fail-silent with sanitized error) + zero-cost backfill; `PATCH /api/settings` validates `pricingSyncEnabled: bool` (default `true`) and `pricingSyncIntervalHours: u64` in `[6, 12, 24, 168]` (default `24`); background task in `main.rs` sleeps 60s at boot, runs one-time backfill, then syncs per settings interval.
- Test: `pricing_sync_routes_settings_validation_and_etag_304`: exercises `GET/POST /api/pricing/sync` against local mock HTTP server (`200` -> `304 Not Modified`), rejects unauthenticated/missing-CSRF `POST`, rejects invalid `pricingSyncIntervalHours`, and verifies single-flight guard.
- Edge cases:
  - Offline/timeout upstream: returns sanitized status without 500 panic and preserves previous cached catalog (test: `pricing_sync_routes_settings_validation_and_etag_304`)
  - `304 Not Modified`: updates `lastSyncedAt` without rewriting catalog rows (test: `pricing_sync_routes_settings_validation_and_etag_304`)
- Verify: `cargo test --workspace --offline --locked` -> full Rust suite passes.

### [ ] T4. Settings page Pricing Catalog Sync card (UI + unit tests)

- Waits on: T3
- Files: `DESIGN.md` (read/verify), `frontend/web/src/lib/routes.ts` (edit), `frontend/web/src/features/settings/logic/settings-pure.ts` (edit), `frontend/web/src/features/settings/services/settings-api.ts` (edit), `frontend/web/src/features/settings/state/settings-state.svelte.ts` (edit), `frontend/web/src/features/settings/ui/PricingSyncCard.svelte` (new), `frontend/web/src/features/settings/ui/SettingsPage.svelte` (edit), `frontend/web/tests/feature-logic.test.ts` (edit)
- Interface: `PricingSyncCard.svelte` displays auto-sync toggle (default on), interval select (`6h`, `12h`, `24h`, `7d`), status badges (`Last synced`, catalog model count, sanitized error), `Save Sync Settings`, `Sync Now`, and `Reset Defaults` actions; pure helpers `extractPricingSyncValues` and `isValidPricingSyncInterval` in `settings-pure.ts`.
- Test: `feature-logic.test.ts` (`extractPricingSyncValues` defaults, interval validation, reset-to-defaults payload).
- Edge cases:
  - Never synced (`lastSyncedAt: null`): renders `"Never synced"` and `0` models cleanly (test: `feature-logic.test.ts`)
  - Sync in progress (`busy`/`running`): disables `Sync Now` and shows loading state without double submission (test: `svelte-check` + `feature-logic.test.ts`)
- Verify: `npm --prefix frontend/web run test:unit && npm --prefix frontend/web run check && npm --prefix frontend/web run build` -> all unit tests, `svelte-check` (0 errors), and production build pass.

### [ ] T5. Update documentation and add Mermaid pricing sync flow diagram

- Waits on: T4
- Files: `docs/pricing-sync.md` (new), `docs/usage-api.md` (edit), `README.md` (edit)
- Interface: Document `GET/POST /api/pricing/sync`, `pricingSyncEnabled` & `pricingSyncIntervalHours` settings, 6-step pricing resolution order, `cached_tokens` cost formula, slim `kv` cache + export exclusion, and zero-cost backfill; include a Mermaid `flowchart TD` diagram covering boot delay, scheduled/manual sync, single-flight guard, `ETag`/`304`, fail-silent fallback, and backfill; cross-link from `docs/usage-api.md` and `README.md`.
- Test: Doc verification against implemented routes, setting keys, and Mermaid fenced block syntax.
- Edge cases: none: documentation-only task; runtime edge cases are covered by T1-T4.
- Verify: `git diff --check && grep -q 'flowchart' docs/pricing-sync.md && grep -q 'pricing-sync.md' README.md` -> clean diff with Mermaid flowchart and doc cross-links.

## Review focus

- Existing `/api/pricing` and `PATCH /api/settings` callers stay backward-compatible: covered by T1 and T3
- Outbound `models.dev` fetch cannot hang, OOM, or leak secrets on error: covered by T2 and T3
- Zero-cost backfill is idempotent and keeps `usageDaily` in sync with `usageHistory`: covered by T2
