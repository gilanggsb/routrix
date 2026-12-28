<!-- plan
status: approved
phase: 1 of 1
-->
# Plan: Per-action loading state, no shared busy lock

**Goal:** Each button shows its own loading state and locks only itself or its resource. A full-page lock stays only for import database and server restart.
**Branch:** fix/per-action-busy (from blocking-process). One commit per task, no push.
**Approach:** `pending: Set<string>` keyed per action, plus an `exclusive` flag for tier C. Rejected: one local flag per component (logic duplicated, no resource lock).
**Assumptions:** Verify uses `npm run check` and `npm run test:unit` in frontend/web. A dialog can not close (Cancel, Esc, backdrop, X) only while its own action is pending; other pending actions never block it.
**Out of scope:** backend changes, dead `usage/ui/PricingRatesCard.svelte`.
**Source:** `.agent/busy-inventory-explore.md` (tiers A/B/C from the last reply).

## Tasks

### T1. Core: pending keys + shared Button for all use cases (native)
- Files: dashboard/logic/action-runner.ts, new dashboard/components/Button.svelte, DashboardShell.css (global `.rx-spin`).
- `runApiAction(ui, key, fn)` adds/removes key in try/finally; `isPending(ui, key|prefix)`; `runExclusive(ui, fn)`. Keep `ui.busy` as a derived value so old callers still compile.
- Button props: `loading`, `loadingLabel`, `disabled`, `variant` (primary/secondary/danger/ghost), `size` (sm/md), `icon`, `iconOnly` + `label` (aria-label + tooltip), `type` (default button), `onclick`, `class`, children, rest attrs.
- Loading: spinner replaces icon, `aria-busy`, disabled. Pending keys stay in state, not in Button.
- Test: unit tests for keys, prefix match, finally on throw, exclusive.

### T2. Bug fixes (native)
- ner-state.svelte.ts:129 and ChangePasswordForm.svelte:21 → try/finally.
- ProxyPoolTable.svelte:69,72: lock Edit/Delete while that row's Test runs.
- ModalDialog.svelte:16: Esc follows the same rule as Cancel.

### T3. Settings (native)
- Split SettingsPage.svelte:17 merge. Each card uses its own key (`save:config`, `save:retention`, `sync:pricing`, `clear:monitoring`, `save:privacy`).
- Draft-only controls never lock. Import database and restart use `runExclusive` + banner "Importing…" / "Restarting…".

### T4. Privacy / NER (native)
- Remove settings `ui.busy` from NerSection.svelte:22. NER actions share key `ner`; settings no longer locks NER or the reverse.
- Download confirm shows a progress label.

### T5. Providers (native)
- Keys `conn:<id>`, `provider:<id>`, `test:model:<id>`. Test/Edit/Delete lock one connection only; toggle provider, bulk delete, and import models lock that provider only.
- Use Button loading on Test all, Import models, Save connection.

### T6. Models + keys (native)
- Aliases and Combos get separate keys (`alias:<id>`, `combo:<id>`, `bulk:aliases`, `bulk:combos`). Key rows use `key:<id>`.

### T7. Proxy pools + console log + cleanup (native)
- Row keys for proxy pools; Button loading on Clear log. Remove derived `ui.busy` if no caller is left.

### T4b. privacyFirewall write lock (native)
- Found after T4: NER saves, rule shortcut, and the privacy save bar each PATCH the full `privacyFirewall` object; server replaces it whole, so overlapping saves lose updates.
- All writes to `privacyFirewall` share one resource key (tier B). Each button still shows its own loading; the others are disabled with no spinner.
- Out of scope: unsaved draft wipe after a reload (pre-existing, reported to user).

Rule for T3–T7: migrate every `<button>` in that feature to `<Button>`, async or not.

### T8. Remaining buttons + guard (opencode)
- Migrate buttons outside T3–T7 (layout, nav, auth, dashboard shared components, dialogs).
- Add a check (lint rule or grep script in `npm run check`) that fails on raw `<button` outside Button.svelte.

## Review focus
- A key that is never removed leaves a button locked: covered by the T1 finally tests.
- Two actions on the same resource running at once: covered by B keys in T5, T6, T7.
- Visual regressions from markup swap: compare each migrated page against current `rx-btn` styles.
- Verify after each task: `npm run check` and `npm run test:unit` pass; `git diff --stat` limited to that task's files.

**Created:** 2026-12-28
