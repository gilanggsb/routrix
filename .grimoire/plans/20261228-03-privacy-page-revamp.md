<!-- plan
status: done
phase: 2 of 2
-->
# Plan: Privacy page revamp

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`. `Read first` paths are in that skill._

**Goal:** Make the Privacy page easy for a new user: few choices up front, details on demand, one Save bar, findings as charts.
**Branch:** feat/privacy-page-revamp (from `development`; phase 1 shrank to a test, so no wait)
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Build to the approved mockup `.grimoire/mockups/privacy.html`, tab by tab, each task leaving the page working. Rejected: one big rewrite (no working state between tasks, hard to review).
**Assumptions:**
- Tabs: Policy, Rules, Findings. The old `#test` hash opens Policy with the Try it drawer open; unknown hashes still go to Policy.
- NER on/off, sensitivity and memory become drafts saved by the Save bar. Download, cancel and Remove model stay immediate (they are actions, not settings).
- Sensitivity is a preset: Balanced = the current server default thresholds; Fewer false alarms = +0.15; Catch more = -0.15, clamped to the valid range. Other saved values show as "Custom" and are kept.
- The idle-unload setting leaves the UI; the saved value (default 5 min) still applies.
- Per-rule "Off" maps to `disabledRules`; Log only / Redact / Block map to `ruleActions`. The Routrix credential rule cannot be turned off (server rule, unchanged).
- Charts are hand-made SVG (no new dependency). Chart colors: Log only `#5f7a99`, Redact `#3b9fd6`, Block `#e0607a` (validated on the dark surface); badges keep their tokens.
- The rules table needs every rule, not only rules with findings: a new read-only endpoint (T2).
- (revised) Repo conventions since the plan was drafted: every button uses `src/features/dashboard/components/Button.svelte` (`check-no-raw-button` fails a raw `<button>`); saves and async actions go through `src/features/dashboard/logic/action-runner.ts` (`runApiAction`, `isPending(ui, 'save:privacy')`); privacyFirewall writes are serialized (`privacy-write-lock.ts`).
- (revised) Already over ~300 lines: `privacy-card-state.svelte.ts` 359, `ner-state.svelte.ts` 325, `NerSection.svelte` 316. A task that edits one of them moves the part it touches into a new file, so the file does not grow.
- Ruling: `fail_open` label is "Send it anyway (riskier)", not the mockup's "Send it with pattern rules applied" - docs say fail_open sends the original except on NER failure - cost if wrong: copy only (2026-12-28).
- Ruling: "pick a mode -> Save bar counts 1" moves to T8; the kept mode dialog still saves at once (2026-12-28).
- Ruling: the NER row stays visible when Mode is Off (as in the mockup) - the model can be set up before turning scanning on - cost if wrong: one hidden row (2026-12-28).
- Ruling: the 375 px tab test now asserts the 3 tabs fit (no scroll) instead of overflow; the page overflow check stays - the old expectation only held with 4 tabs - cost if wrong: a long tab label could scroll unnoticed (2026-12-28).
- Ruling: the Findings "noisy rule" shortcut dialog is removed; a top rule now opens Rules filtered to it, where Off and actions live (as in the mockup) - cost if wrong: one extra click to turn a rule off (2026-12-28).
**Out of scope:** Per-key override restyle (next phase). Coachmark / onboarding. Server findings changes.
**Security:** New endpoint lists rule ids and categories: must sit behind dashboard auth like other `/api/privacy/*` routes: covered by T2 (unauthenticated request test). Allowlist regex input is user text: keeps the server-side validation, covered by T5.
**Previous phase:** .grimoire/plans/20261228-02-privacy-draft-rebase.md
**Created:** 2026-12-28 16:25 (WIB)
**Updated:** 2026-12-28 22:30 (WIB)

Each UI task updates the e2e specs it breaks. Files stay under ~300 lines; split a component when it would pass that.

## Tasks

### [x] T1. DESIGN.md: new patterns from the mockup

- Loaded: references/ui-design.md, references/ui-design-template.md; skills: none

- CODER: native
- Waits on: none
- Read first: references/ui-design.md, references/ui-design-template.md
- Files: DESIGN.md (edit)
- Interface: documents segmented control (radiogroup, arrow keys), summary list, side drawer, warning badge, stacked bar and horizontal bar charts (colors above, 2px gaps, legend, table view), "(changed)" marker.
- Verify: each new pattern has tokens, states and a11y notes; no new color outside the chart palette.

### [x] T2. Server: list all privacy rules

- Loaded: references/code-rules.md (earlier); skills: none

- CODER: native
- Waits on: none
- Read first: references/code-rules.md
- Files: apps/server/src/features/privacy/rules_api.rs (new), routes.rs, api.rs (edit), tests beside it; frontend settings-api.ts (edit)
- Interface: `GET /api/privacy/rules` -> `{ rules: [{ id, category, source: "builtin" | "catalog" | "custom", locked: bool }] }`, sorted by id. Public API: needs approval with this plan.
- Test: includes `pii-email`, a catalog id, a custom rule; `routrix-known-credential` is marked `locked: true`; no session -> 401.
- Verify: `cargo test -p server privacy` -> pass; `cargo clippy` clean.

### [x] T3. Policy tab: Mode card

- Loaded: references/code-rules.md, references/ui-design.md (earlier); skills: none

- CODER: native
- Waits on: T1
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: PrivacyModePresets.svelte, PrivacyGuardFailure.svelte, PrivacyFirewallCard.svelte (edit)
- Interface: 4 radio cards with subtitles; "Use recommended actions" link; "If checking fails" row inside the card.
- Test (e2e): pick a mode -> Save bar counts 1; recommended link sets the categories.
- Verify: `make check`, `make test-unit`, privacy e2e specs pass.

### [x] T4. Policy tab: "What to look for" card

- Loaded: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md (earlier); skills: none

- CODER: native
- Waits on: T2, T3
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: PrivacyCategoryGrid.svelte (rewrite as summary + segmented list), NerSection.svelte, NerReadyControls.svelte, ner-state.svelte.ts, privacy-card-state.svelte.ts, logic/privacy-summary.ts (new) + unit test
- Interface: `groupByAction(cats, nerOn): Record<Action, string[]>`; `sensitivityPreset(thresholds): 'fewer' | 'balanced' | 'more' | 'custom'`; exceptions line "N rules have their own action" and per-row badge link to Rules with Changed only on.
- Test (unit): grouping skips NER types when NER is off; credentials always in Block; preset round-trip; custom kept. (e2e): Customize per type -> segmented change -> Save; NER toggle is a draft (no save until Save).
- Edge cases: mode Off hides the list; model not downloaded/downloading/failed rows; NER off hides names and addresses.
- Verify: as T3.

### [x] T5. Rules tab

- Loaded: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md (earlier); skills: none

- CODER: native
- Waits on: T2
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: PrivacyRuleControls.svelte, PrivacyRuleActions.svelte, CustomRulesEditor/Table/Form/Io.svelte (edit, regroup), new RulesTable.svelte
- Interface: "Always allow" card (Exact/Pattern, chips); one table of all rules (search, data type filter, Changed only, Own action badge); action select "Same as type (X)" / Off / Log only / Redact / Block; Add and Edit custom rule; import/export kept.
- Test (e2e): set a rule Off -> `disabledRules`; set Redact -> `ruleActions`; Changed only filter; credential rule has no Off; invalid pattern shows the server error.
- Verify: as T3.

### [x] T6. Try it drawer

- Loaded: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md (earlier); skills: none

- CODER: native
- Waits on: T3
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: PrivacyTestText.svelte (to drawer), PrivacyPage.svelte, PrivacyTabs.svelte, logic/tabs.ts + test
- Interface: header button "Try it" opens a side drawer (focus trap, Esc closes, focus returns); `#test` -> Policy + drawer open.
- Test: tabs unit test for `#test`; e2e for partial and busy banners still pass.
- Verify: as T3.

### [x] T7. Findings charts

- Loaded: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md (earlier); skills: dataviz (earlier, palette)

- CODER: native
- Waits on: T1
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: FindingsDaily.svelte (SVG stacked by action), FindingsBars.svelte (category, API key), FindingsRulesCard.svelte (jump to Rules), PrivacyFindingsTab.svelte, logic/findings.ts + test
- Interface: hover tooltip per bar; legend; "Show as table" toggle; empty state.
- Test (unit): chart scale and stacking from `daily` (zero days, one huge day). (e2e): table view shows the same totals.
- Verify: as T3.

### [x] T8. Save bar, confirm and leave guard

- Loaded: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md (earlier); skills: none

- CODER: native
- Waits on: T4, T5
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: PrivacySaveBar.svelte, privacy-card-state.svelte.ts (edit)
- Interface: list of changes; mode change asks to confirm on Save; `beforeunload` warns with unsaved changes.
- Test (e2e): change list text; confirm cancel keeps drafts; Discard clears all.
- Verify: as T3.

### [x] T9. Docs and cleanup

- Loaded: none (docs only); skills: none

- CODER: native
- Waits on: T3-T8
- Read first: none: docs and a file delete, no code or UI change
- Files: docs/privacy-firewall.md, docs/ner.md (edit); delete .grimoire/mockups/privacy.html
- Verify: `make test` -> all pass; docs match the new labels.

## Review focus

- Drafts lost or saved twice once NER moves to the Save bar: T4, T8.
- Off vs `disabledRules` mapping and the locked credential rule: T5.
- Old `#test` links and e2e specs that used old labels: T6 and each UI task.

## Later phases

- Phase 3: per-key override in the same pattern (Use the global policy / Use its own policy) - plan after phase 2 ships.
