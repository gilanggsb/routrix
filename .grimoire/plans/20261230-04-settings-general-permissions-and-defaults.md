<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Settings General Tab — Chat Permissions & Gateway Routing Defaults

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`. `Read first` paths are in that skill._

**Goal:** Enrich `/dashboard/settings` (`General` tab) by centralizing `Chat Assistant Permissions` (`chatUsageAccess` & `chatPrivacyAccess`, removed from Usage & Privacy pages) and adding configurable `Gateway Routing Defaults` (`upstreamHandshakeTimeoutSecs` & `upstreamIdleTimeoutSecs`) backed by `StreamLimits`.
**Branch:** feat/settings-general-defaults
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Reuse existing `PATCH /api/settings` keys for chat permissions + add two bounded integer settings (`upstreamHandshakeTimeoutSecs`, `upstreamIdleTimeoutSecs`) wired into `StreamLimits` - keeps all gateway defaults in one place without duplicating settings endpoints. Rejected: keeping chat toggles scattered across Usage/Privacy, or adding unrequested per-provider timeout overrides.
**Assumptions:** `ChatUsageAccessCard.svelte` and `ChatPrivacyAccessCard.svelte` are removed from `UsagePage` and `PrivacyPage`; their existing `chat-usage-access` and `chat-privacy-access` logic/tests remain valid. Default `StreamLimits` remain `60s` handshake / `120s` idle when unset.
**Out of scope:** Per-provider timeout overrides, automatic 429 retry count UI (handled by existing combo/provider fallback order).
**Security:** none: `chatUsageAccess` / `chatPrivacyAccess` use existing authenticated `PATCH /api/settings`; timeout values are bounded integers (`10..=300` and `15..=600` seconds) validated server-side.
**Created:** 2026-12-30 14:58 (+07:00)
**Updated:** 2026-12-30 15:21 (+07:00)

## Tasks

### [x] T1. Move Chat Assistant Permissions into Settings General tab

- Loaded: references/code-rules.md (earlier), references/ui-design.md (earlier), references/ui-design-rules.md (earlier); skills: grimoire

- Waits on: none
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: frontend/web/src/features/settings/state/settings-state.svelte.ts (edit), frontend/web/src/features/settings/ui/ChatPermissionsSection.svelte (new), frontend/web/src/features/settings/ui/SettingsPage.svelte (edit), frontend/web/src/features/usage/ui/UsagePage.svelte (edit), frontend/web/src/features/privacy/ui/PrivacyPage.svelte (edit)
- Interface: `ChatPermissionsSection` renders Precision Rows (`Allow Chat to query usage`, `Allow Chat to inspect & edit privacy rules`) in `SettingsPage` `General` tab using `settings.ts` (`saveChatUsageAccessAction` / `saveChatPrivacyAccessAction` or `patchSettings`) and triggers `SuccessToast`; `ChatUsageAccessCard` and `ChatPrivacyAccessCard` removed from `UsagePage` and `PrivacyPage`.
- Test: `npm run check && npm run test:unit` passes; `UsagePage` and `PrivacyPage` no longer render chat access cards.
- Edge cases:
  - `exclusive` (`import:db`, `restart`, `update`): disables both permission controls.
  - Failed `PATCH /api/settings`: reverts select to previous saved value and surfaces `ErrorToast`.
- Verify: `cd frontend/web && npm run check && npm run test:unit` -> 0 errors, all unit tests pass.

### [x] T2. Add upstreamHandshakeTimeoutSecs and upstreamIdleTimeoutSecs to Rust settings and StreamLimits

- Loaded: references/code-rules.md (earlier); skills: grimoire

- Waits on: none
- Read first: references/code-rules.md
- Files: apps/server/src/features/settings/repo.rs (edit), apps/server/src/features/gateway/handlers.rs (edit), apps/server/src/api_tests/ (edit or new test in settings/gateway tests)
- Interface: `PATCH /api/settings` accepts optional integer `upstreamHandshakeTimeoutSecs` (`10..=300`, default `60`) and `upstreamIdleTimeoutSecs` (`15..=600`, default `120`), rejecting out-of-range or non-integer values with `400`; gateway executor resolves `StreamLimits` from projected settings with `StreamLimits::default()` fallback.
- Test: Rust unit/API tests verify valid save + `StreamLimits` resolution and `400` rejection on out-of-range/invalid types.
- Edge cases:
  - Missing/null keys in stored settings JSON: fall back to `60s` handshake and `120s` idle.
  - Out-of-range (`<10` or `>300` handshake; `<15` or `>600` idle) or string/float input: returns `400 Bad Request`.
- Verify: `cargo test --manifest-path Cargo.toml settings` -> all settings tests pass.

### [x] T3. Wire Gateway Routing Defaults into SettingsConfigCard and draft tracking

- Loaded: references/code-rules.md (earlier), references/ui-design.md (earlier), references/ui-design-rules.md (earlier); skills: grimoire

- Waits on: T2
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: frontend/web/src/features/settings/logic/settings-pure.ts (edit), frontend/web/src/features/settings/logic/settings-tabs.ts (edit), frontend/web/src/features/settings/state/settings-state.svelte.ts (edit), frontend/web/src/features/settings/ui/SettingsConfigCard.svelte (edit), frontend/web/tests/settings-tabs.test.ts (edit), frontend/web/tests/settings-actions.test.ts (edit)
- Interface: `SettingsFormValues` adds `upstreamHandshakeTimeoutSecs: 30 | 60 | 120 | 180` (default `60`) and `upstreamIdleTimeoutSecs: 60 | 120 | 300 | 600` (default `120`); `SettingsConfigCard` renders both as Precision Rows `14rem` `<select>` controls under `Routing`, tracked in `dirtyTabs.general`.
- Test: `tests/settings-tabs.test.ts` & `tests/settings-actions.test.ts`: dirty tracking detects timeout changes and clears on save; `saveSettingsFormAction` patches both fields.
- Edge cases:
  - Unknown/out-of-preset server values: falls back safely to default `60` / `120` in `extractSettingsFormValues`.
- Verify: `cd frontend/web && npm run check && npm run test:unit` -> 0 errors, all unit tests pass.

### [x] T4. Update DESIGN.md, Playwright E2E tests, and run full verification

- Loaded: references/code-rules.md (earlier), references/ui-design.md (earlier), references/ui-design-rules.md (earlier); skills: grimoire

- Waits on: T1, T3
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: DESIGN.md (edit), frontend/web/tests/settings-revamp-ui.spec.ts (edit)
- Interface: `DESIGN.md` `Settings` section notes `Chat Assistant Permissions` and timeout defaults in `General`; `settings-revamp-ui.spec.ts` tests toggling chat permissions and saving timeout defaults with `SuccessToast` and `375px`/`1440px` overflow checks.
- Test: `settings-revamp-ui.spec.ts` and `npm run build` pass.
- Edge cases:
  - `375px` mobile viewport: new `General` rows stack cleanly with zero horizontal overflow.
- Verify: `cd frontend/web && npm run check && npm run test:unit && npm run build && npx playwright test -c tests/settings-revamp-playwright.config.ts tests/settings-revamp-ui.spec.ts` -> all checks pass.

## Review focus

- Removing `ChatUsageAccessCard` / `ChatPrivacyAccessCard` from Usage/Privacy does not break `chat-usage-access` or `chat-privacy-access` unit/E2E tests: covered by T1 & T4.
- Rust `StreamLimits` bounds validation rejects invalid `PATCH /api/settings` payloads cleanly: covered by T2.
