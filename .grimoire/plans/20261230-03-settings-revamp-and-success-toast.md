<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Settings Revamp & Global Success Toast

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`. `Read first` paths are in that skill._

**Goal:** Revamp `/dashboard/settings` into a 3-tab Linear/Raycast-inspired Precision Rows layout (`General`, `Data & Sync`, `Security & System`) with zero bento boxes, unified modal confirmations, drawer JSON editor, unsaved draft tracking, skeleton loading, and a global auto-dismissing Success Toast across dashboard pages.
**Branch:** feat/settings-revamp-success-toast
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** 3-tab `?tab=` Precision Rows layout (hairline-separated 2-column rows with a uniform `14rem` right-aligned control width) + shared `SuccessToast` in `dashboard/ui` - eliminates bento card soup and keeps every select/input aligned on both edges. Rejected: bento cards, GitHub boxed sections, left sub-nav rail.
**Assumptions:** No backend API changes needed; `StatusBanner` stays for modal-local errors/notices and `exclusiveLabel` stays as a page-level lock banner; `ErrorToast` remains manual-dismiss.
**Out of scope:** New backend settings, editable `Dashboard Login` / `MITM Sudo` toggles, changes to `Privacy` / `Providers` internal card logic beyond page-level success toast.
**Security:** none: no auth, session, token, crypto, or trust-boundary changes; existing re-auth modals for DB import and server restart stay intact.
**Created:** 2026-12-30 13:13 (+07:00)
**Updated:** 2026-12-30 14:39 (+07:00)

## Tasks

### [x] T1. Update DESIGN.md for Success Toast & Settings 3-tab rules

- Loaded: references/ui-design.md (earlier), references/ui-design-rules.md (earlier), references/ui-design-template.md; skills: grimoire

- Waits on: none
- Read first: references/ui-design.md, references/ui-design-rules.md, references/ui-design-template.md
- Files: DESIGN.md (edit)
- Interface: Document `SuccessToast` (`--rx-success` border, `role="status"`, auto-dismiss 4500ms + manual `X`, z-index/positioning parity with `ErrorToast`) and Settings 3-tab `?tab=general|data|security` Precision Rows (no bento boxes, `1px` hairline dividers, `14rem` right-aligned controls) + drawer `Advanced JSON` + unified `ModalDialog` confirmations.
- Test: manual diff check: `DESIGN.md` contains updated `Feedback & Modals` and `Settings (/dashboard/settings)` sections.
- Edge cases:
  - none: documentation-only update matching existing `--rx-*` tokens.
- Verify: `grep -n "SuccessToast\|tab=general" DESIGN.md` -> matching lines printed.

### [x] T2. Add shared SuccessToast component and adopt across dashboard pages

- Loaded: references/code-rules.md (earlier), references/ui-design.md (earlier), references/ui-design-rules.md (earlier); skills: grimoire

- Waits on: T1
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: frontend/web/src/features/dashboard/ui/SuccessToast.svelte (new), frontend/web/src/features/dashboard/ui/DashboardShell.css (edit), frontend/web/src/features/settings/ui/SettingsPage.svelte (edit), frontend/web/src/features/providers/ui/ProvidersPage.svelte (edit), frontend/web/src/features/keys/ui/KeysPage.svelte (edit), frontend/web/src/features/models/ui/ModelsPage.svelte (edit), frontend/web/src/features/proxy-pools/ui/ProxyPoolsPage.svelte (edit), frontend/web/src/features/console-log/ui/ConsoleLogPage.svelte (edit), frontend/web/src/features/privacy/ui/PrivacyPage.svelte (edit), frontend/web/src/features/usage/ui/UsagePage.svelte (edit), frontend/web/tests/success-toast.spec.ts (new)
- Interface: `SuccessToast({ message: string; title?: string; durationMs?: number; ondismiss: () => void })` with `role="status"`, `aria-live="polite"`, `--rx-success` border, auto-dismiss timer (default `4500` ms, cleared on unmount/message change), and `X` dismiss button; page-level `notice` props move from `StatusBanner` to `SuccessToast`.
- Test: `tests/success-toast.spec.ts`: renders `role="status"` toast on notice, auto-dismisses after timer, and manual `X` dismisses immediately without stealing focus from `ErrorToast`.
- Edge cases:
  - Rapid consecutive notices: previous timer resets on `message` change.
  - Both `ErrorToast` and `SuccessToast` active: stack cleanly without overlapping at `375px` and `1440px`.
  - `durationMs <= 0`: disables auto-dismiss timer (manual dismiss only).
- Verify: `cd frontend/web && npm run check && npx playwright test -c tests/error-toast-playwright.config.ts tests/success-toast.spec.ts` -> 0 errors, all toast tests pass.

### [x] T3. Add Settings tab routing, draft state, and unsaved tracking

- Loaded: references/code-rules.md (earlier), references/ui-design.md (earlier), references/ui-design-rules.md (earlier); skills: grimoire

- Waits on: T1
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: frontend/web/src/features/settings/logic/settings-tabs.ts (new), frontend/web/src/features/settings/state/settings-state.svelte.ts (edit), frontend/web/tests/settings-tabs.test.ts (new), frontend/web/tests/settings-actions.test.ts (edit)
- Interface: `SettingsTab = 'general' | 'data' | 'security'`; `parseSettingsTab(search: string): SettingsTab`; `SettingsState` tracks per-tab draft values and `dirtyTabs: Record<SettingsTab, boolean>` across tab switches, clearing dirty flag on successful save.
- Test: `tests/settings-tabs.test.ts` & `tests/settings-actions.test.ts`: parses `?tab=` with `'general'` fallback, preserves drafts across tab switches, clears dirty state on save.
- Edge cases:
  - Unknown `?tab=foo`: falls back to `'general'`.
  - Server reload while dirty: preserves unsaved draft or resets cleanly after explicit save/reset.
- Verify: `cd frontend/web && npm run test:unit` -> all unit tests pass.

### [x] T4. Revamp SettingsPage, cards, drawer JSON editor, modals, and skeleton loading

- Loaded: references/code-rules.md (earlier), references/ui-design.md (earlier), references/ui-design-rules.md (earlier), references/ui-design-mockup.md (earlier); skills: grimoire

- Waits on: T2, T3
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md, references/ui-design-mockup.md
- Files: frontend/web/src/features/settings/ui/SettingsPage.svelte (edit), frontend/web/src/features/settings/ui/SettingsPage.css (edit), frontend/web/src/features/settings/ui/SettingsConfigCard.svelte (edit), frontend/web/src/features/settings/ui/MonitoringRetentionCard.svelte (edit), frontend/web/src/features/settings/ui/PricingSyncCard.svelte (edit), frontend/web/src/features/settings/ui/DatabaseRecoveryCard.svelte (edit), frontend/web/src/features/settings/ui/UpdateCard.svelte (edit), frontend/web/src/features/settings/ui/ServerRestartCard.svelte (edit), frontend/web/src/features/settings/ui/PrivacyLinkCard.svelte (delete)
- Interface: `SettingsPage` renders `role="tablist"` (`General`, `Data & Sync`, `Security & System`) synced with `?tab=` and `(unsaved)` indicator; Linear/Raycast-inspired Precision Rows layout (no bento/card boxes, uppercase section kickers, `1px` hairline row dividers, uniform `14rem` right-aligned controls on desktop collapsing to `100%` at `<=860px`); compact `2.2rem` inputs/selects with subtle hover/focus borders and `appearance: none` + `padding-right: 2.35rem` `<select>` chevrons; `UpdateCard` (in-app update) placed in `Security & System` tab keeping `state.applyUi.exclusive` lock; skeleton rows while `state.loading`; `SettingsConfigCard` opens `Advanced JSON` in `ModalDialog` (`placement="drawer"`); `MonitoringRetentionCard` uses `ModalDialog` to confirm turning disk persistence `Off` and `Clear`; `PrivacyLinkCard` removed.
- Test: `npm run check && npm run build` passes with zero raw buttons or type errors.
- Edge cases:
  - `exclusive` (`import:db`, `restart`, or `apply` update): disables tab actions and keeps `exclusiveLabel` banner visible.
  - Narrow viewport (`375px`): tabs wrap/scroll cleanly without horizontal overflow.
  - Keyboard navigation: `ArrowLeft`/`ArrowRight` moves focus across tabs and updates `?tab=`.
- Verify: `cd frontend/web && npm run check && npm run build` -> exit 0.

### [x] T5. Update & add Playwright UI tests for Settings revamp (375px & 1440px)

- Loaded: references/code-rules.md (earlier), references/ui-design.md (earlier), references/ui-design-rules.md (earlier); skills: grimoire

- Waits on: T4
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: frontend/web/tests/privacy-firewall-settings-ui.spec.ts (edit), frontend/web/tests/settings-revamp-ui.spec.ts (new)
- Interface: E2E coverage for 3-tab switching & `?tab=` URL sync, draft preservation + `(unsaved)` badge, drawer `Advanced JSON`, `ModalDialog` confirmation for `Off`/`Clear`, skeleton loading, `SuccessToast` auto-dismiss, and layout checks at `375px` & `1440px`.
- Test: `tests/settings-revamp-ui.spec.ts` & `tests/privacy-firewall-settings-ui.spec.ts`: all assertions pass at `375px` and `1440px` with zero horizontal overflow.
- Edge cases:
  - `privacy-firewall-settings-ui.spec.ts`: updated to reflect removal of `PrivacyLinkCard` from `/dashboard/settings` (Privacy link lives in sidebar).
- Verify: `cd frontend/web && npm run test:unit && npx playwright test tests/settings-revamp-ui.spec.ts tests/privacy-firewall-settings-ui.spec.ts` -> all tests pass.

## Review focus

- SuccessToast + ErrorToast stacking and focus management at `375px` and `1440px`: covered by T2.
- Draft state not clobbered by `$effect` on tab switch: covered by T3 and T5.
- `PrivacyLinkCard` removal breaking existing `privacy-firewall-settings-ui.spec.ts`: covered by T5.
