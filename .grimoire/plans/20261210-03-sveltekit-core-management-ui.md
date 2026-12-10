<!-- plan
status: done
phase: 1 of 1
-->
# Plan: P6 SvelteKit Core Management Dashboard UI & Separated CSS Architecture

_Approved by user (`/goal oke setuju jalankan semua hanya request permission jika sangat crucial aja`) on branch `feat/initial-skeleton` (`2026-12-10 09:56 WIB`)._

**Goal:** Deliver a full-featured SvelteKit Core Management Dashboard wired to the P1–P5 Rust backend APIs with strictly separated `.css` style files (zero inline `<style>` in `.svelte`), resolve the P5 non-blocking `rotate_encryption_key` (`proxyPools.data`) note, register SPA static routes in `apps/server`, and verify everything with persistent-DB Playwright E2E and independent `research` subagent review.
**Branch:** feat/initial-skeleton
**Approach:** Pair every Svelte component/route cleanly with an external `.css` file scoped by a root class (`LoginForm.css`, `login.css`, `chat.css`, `fixture.css`, `DashboardShell.css`, etc.); build a shared CSRF/re-auth API client over `auth-api.ts`; expose `/dashboard` + `/dashboard/{providers,keys,models,proxy-pools,usage,settings}` while preserving `/dashboard/chat` as the post-login redirect target and keeping `/`, `/dashboard/login`, `/dashboard/fixture` backward compatible.
**Out of scope:** Legacy Next.js deferred subsystems (`134 DEFERRED_OUT_OF_CORE` routes in `.grimoire/evidence/P5-176-route-cutover-matrix.md`: OAuth browser flows, pxpipe, headroom, tunnel, CLI tool config editors, TTS/media/video, OIDC/SAML).
**Previous phase:** `.grimoire/plans/20261210-02-compatibility-corpus-cutover-readiness.md` (committed at `fd2c13e`)
**Next phase:** `.grimoire/plans/20261210-04-feature-sliced-ui-refactor.md` (done)
**Created:** 2026-12-10 09:56 (WIB)
**Updated:** 2026-12-10 11:08 (WIB)

## Tasks

### [x] T1. Ekstraksi & Pemisahan Style Eksisting ke File CSS Terpisah (`frontend/web/src`)
- Files: `frontend/web/src/app.css`, `frontend/web/src/features/auth/ui/LoginForm.svelte` + `LoginForm.css`, `frontend/web/src/routes/dashboard/login/+page.svelte` + `login.css`, `frontend/web/src/routes/dashboard/chat/+page.svelte` + `chat.css`, `frontend/web/src/routes/dashboard/fixture/+page.svelte` + `fixture.css`
- Contract: Zero `<style>` tags in any `.svelte` file; each component/page imports its paired `.css` file using a dedicated root wrapper class so selectors do not bleed across pages.
- Verify: `npm --prefix frontend/web run check && npm --prefix frontend/web run build && npm --prefix frontend/web run test:e2e`

### [x] T2. Backend Polish, Static Route Serving & Test Provisioning (`apps/server`)
- Files: `apps/server/src/db.rs`, `apps/server/src/main.rs`, `apps/server/src/bin/provision_test_auth.rs`
- Contract:
  - `rotate_encryption_key` re-seals `proxyPools.data` alongside `apiKeys` and `providerConnections`.
  - `main.rs::with_static` serves static HTML for `/dashboard` and `/dashboard/{providers,keys,models,proxy-pools,usage,settings}` while preserving `/` and `404 "not found"` on missing assets.
  - `provision_test_auth.rs` accepts optional `--key-file <path>` provisioning a 32-byte v1 `FileExternalKeyProvider` key file for E2E persistence runs.
- Verify: `cargo fmt --check && cargo test --workspace --offline --locked`

### [x] T3. Shared API Client & Core Dashboard Shell (`frontend/web/src/`)
- Files: `frontend/web/src/features/auth/services/auth-api.ts`, `frontend/web/src/lib/api-client.ts`, `frontend/web/src/features/dashboard/components/DashboardShell.svelte` + `DashboardShell.css`, `frontend/web/src/routes/dashboard/+page.svelte` + `dashboard.css`, `frontend/web/src/routes/dashboard/chat/+page.svelte` + `chat.css`
- Verify: `npm --prefix frontend/web run check && npm --prefix frontend/web run build`

### [x] T4. Core Management Pages (`providers`, `keys`, `models`, `proxy-pools`, `usage`, `settings`)
- Files:
  - `frontend/web/src/routes/dashboard/providers/+page.svelte` + `providers.css`
  - `frontend/web/src/routes/dashboard/keys/+page.svelte` + `keys.css`
  - `frontend/web/src/routes/dashboard/models/+page.svelte` + `models.css`
  - `frontend/web/src/routes/dashboard/proxy-pools/+page.svelte` + `proxy-pools.css`
  - `frontend/web/src/routes/dashboard/usage/+page.svelte` + `usage.css`
  - `frontend/web/src/routes/dashboard/settings/+page.svelte` + `settings.css`
- Verify: `npm --prefix frontend/web run check && npm --prefix frontend/web run build`

### [x] T5. Persistent Dashboard Browser E2E, Independent Review & Full Verification
- Files: `frontend/web/package.json`, `frontend/web/playwright.dashboard.config.ts`, `frontend/web/scripts/run-dashboard-e2e.mjs`, `frontend/web/tests/dashboard-management.spec.ts`, `.grimoire/plans/20261210-03-sveltekit-core-management-ui.md`, `.grimoire/progress.md`
- Verify: `cargo fmt --check && cargo test --workspace --offline --locked && cargo test --workspace --features server/e2e-fixture --offline --locked && npm --prefix frontend/web run check && npm --prefix frontend/web run build && npm --prefix frontend/web run test:e2e && npm --prefix frontend/web run test:e2e:production-auth && npm --prefix frontend/web run test:e2e:dashboard`
