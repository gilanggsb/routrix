---
title: P8 Extract Feature Logic Modules & Unit Tests
status: in-progress
branch: feat/initial-skeleton
---

# P8 — Extract Script Logic into `features/*/logic/*.ts` & Pure Logic Unit Tests

## Goal
Align every feature domain under `frontend/web/src/features/` with the 3-layer architecture (`logic/`, `services/`, `ui/` + `*.css`), extracting non-UI state transitions, input parsing/validation, payload construction, export formatting/download, and action orchestration (`busy`/`errorMsg`/`notice`) out of `.svelte` `<script>` blocks into testable `features/<domain>/logic/*.ts` modules.

## Tasks
- [x] **T1**: Add shared `features/dashboard/logic/action-runner.ts` (`MutationResult`, `runApiAction`), extract `features/dashboard/logic/shell.ts` (`DASHBOARD_NAV_ITEMS`, `probeHealth`) and `features/auth/logic/fixture.ts` (`FixtureState`, `runFixtureSmoke`), and slim `DashboardShell.svelte` + `FixtureSmokePanel.svelte`.
- [ ] **T2**: Extract `features/providers/logic/providers.ts` and `features/keys/logic/keys.ts` (draft initializers, pure payload builders, CRUD/validation action wrappers) and slim `ProvidersPage.svelte`, `ProviderConnectionForm.svelte`, `ProviderNodeForm.svelte`, `SsrfTargetValidator.svelte`, `KeysPage.svelte`, and `ApiKeyForm.svelte` while preserving capture-and-clear secret handling.
- [ ] **T3**: Extract `features/models/logic/models.ts`, `features/proxy-pools/logic/proxy-pools.ts`, `features/usage/logic/usage.ts`, and `features/settings/logic/settings.ts` and slim the corresponding 11 `.svelte` files while preserving capture-and-clear secret handling (`poolPassword`, `reauthPassword`).
- [ ] **T4**: Add `frontend/web/tests/feature-logic.test.ts` + `"test:unit"` script in `frontend/web/package.json`, run `cargo fmt --check`, `test:unit`, `svelte-check`, `vite build`, and all 3 Playwright suites sequentially, complete independent `research` review (`APPROVED`), and update `.grimoire/plans/` + `.grimoire/progress.md`.
