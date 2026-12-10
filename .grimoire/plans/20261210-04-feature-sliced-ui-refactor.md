<!-- plan
status: done
phase: 1 of 1
-->
# Plan: P7 Thin Routes & Componentized Feature-Sliced UI Architecture

_Approved by user (`/goal oke jalanin`) on branch `feat/initial-skeleton` (`2026-12-10 11:18 WIB`)._

**Goal:** Refactor `frontend/web/src/routes/` into pure thin entry gates (~10–25 lines per `+page.svelte`), moving all UI state, domain API services, sub-components, and paired `.css` files cleanly into modular feature slices under `frontend/web/src/features/<domain>/` with zero inline `<style>` tags and zero E2E regressions.
**Branch:** feat/initial-skeleton
**Approach:** Mirror `features/auth/` (`services/`, `ui/` + `.css`) across `dashboard`, `providers`, `keys`, `models`, `proxy-pools`, `usage`, and `settings`; extract shared `StatusBanner.svelte` to eliminate repeated error/notice banners; preserve every DOM ID, ARIA label/role, redirect contract, and secret-clearing invariant verified by P6 E2E.
**Previous phase:** `.grimoire/plans/20261210-03-sveltekit-core-management-ui.md` (committed at `16493f6`)
**Next phase:** `.grimoire/plans/20261210-05-extract-feature-logic.md` (T1–T4 complete, independently APPROVED)
**Created:** 2026-12-10 11:18 (WIB)
**Updated:** 2026-12-10 11:37 (WIB)

## Tasks

### [x] T1. Shared UI Primitives & `features/dashboard` Extraction (`Overview` + `Chat`)
- Files: `features/dashboard/ui/StatusBanner.svelte`, `features/dashboard/services/overview-api.ts`, `features/dashboard/ui/DashboardOverview.svelte` + `DashboardOverview.css`, `features/dashboard/ui/DashboardChatPanel.svelte` + `DashboardChatPanel.css`, `routes/dashboard/+page.svelte`, `routes/dashboard/chat/+page.svelte` (remove `routes/dashboard/{dashboard.css,chat/chat.css}`)
- Verify: `npm --prefix frontend/web run check && npm --prefix frontend/web run build`

### [x] T2. Feature-Slice `features/providers` & `features/keys` + Thin Routes
- Files: `features/providers/services/providers-api.ts`, `features/providers/ui/{SsrfTargetValidator,ProviderConnectionForm,ProviderConnectionTable,ProviderNodeForm,ProviderNodeTable,ProvidersPage}.svelte` + `ProvidersPage.css`; `features/keys/services/keys-api.ts`, `features/keys/ui/{ApiKeyForm,ApiKeyTable,KeysPage}.svelte` + `KeysPage.css`; `routes/dashboard/{providers,keys}/+page.svelte` (remove `routes/dashboard/{providers/providers.css,keys/keys.css}`)
- Verify: `npm --prefix frontend/web run check && npm --prefix frontend/web run build`

### [x] T3. Feature-Slice `features/models`, `features/proxy-pools`, `features/usage`, `features/settings` + Thin Routes
- Files: `features/models/{services/models-api.ts,ui/{ModelAliasForm,ModelAliasTable,ComboForm,ComboTable,ModelsPage}.svelte,ModelsPage.css}`, `features/proxy-pools/{services/proxy-pools-api.ts,ui/{ProxyPoolForm,ProxyPoolTable,ProxyPoolsPage}.svelte,ProxyPoolsPage.css}`, `features/usage/{services/usage-api.ts,ui/{UsageStatsCards,UsageHistoryTable,RequestDetailsPanel,UsagePage}.svelte,UsagePage.css}`, `features/settings/{services/settings-api.ts,ui/{SettingsConfigCard,DatabaseRecoveryCard,SettingsPage}.svelte,SettingsPage.css}`, `routes/dashboard/{models,proxy-pools,usage,settings}/+page.svelte` (remove corresponding `.css` in `routes/`)
- Verify: `npm --prefix frontend/web run check && npm --prefix frontend/web run build`

### [x] T4. Fixture Consistency, Full Verification & Independent Review
- Files: `features/auth/ui/FixtureSmokePanel.svelte` + `FixtureSmokePanel.css`, `routes/dashboard/fixture/+page.svelte` (remove `routes/dashboard/fixture/fixture.css`), `.grimoire/plans/20261210-04-feature-sliced-ui-refactor.md`, `.grimoire/progress.md`
- Verify: `cargo fmt --check && npm --prefix frontend/web run check && npm --prefix frontend/web run build && npm --prefix frontend/web run test:e2e && npm --prefix frontend/web run test:e2e:production-auth && npm --prefix frontend/web run test:e2e:dashboard`
