<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Privacy firewall phase 4: per-key policy, Privacy page, findings, plus small leftovers

_Run or resume: read `references/plan-execute.md`._

**Goal:** As in roadmap row 4 of `docs/privacy-firewall.md` (:538): per-key privacy policy (schema v9 `apiKeys.privacyPolicy`, import gate, override in the API key modal), a Privacy page with 4 tabs (Policy, Custom rules, Test text, Findings; the Settings card moves there), aggregate tables `privacyFindingsDaily` and `privacyHeuristicPrefixes` with a 90-day retention job, and `onGuardFailure`; plus the small leftovers from phase 3b.
**Branch:** feat/privacy-firewall-phase4, from an up-to-date `development` (`fdac08e`)
**Commits:** one per task (`T<n>: <summary>`), no push
**Approach:** Follow the docs (:384-399 Logs and dashboard, :504-521 SQLite design, :405-423 guards). Backend first (schema, resolution, writes, API), then the UI, then leftovers, docs, close-out. Every task follows Grimoire code-rules: files ≤ ~300 lines, functions ≤ ~50, one job per module, UI logic outside components. Files already over ~300 (usage/repo.rs 558, import_repo.rs 378, keys/repo.rs 371, models.rs 321, export_repo.rs 312, migrations_import_tests.rs 795) are only touched with one-line hooks; new logic goes in new modules and new test files.
**Assumptions:**
- Per-key override (decided with the mockup, 2026-12-23): a key override sets `mode`, category actions, `disabledRules`, `ruleActions` and `onGuardFailure`; the allowlist and custom rules always come from the global policy. `NULL` = use global. Validation is the same as for the global policy; credential rules always block and can never be disabled. The dashboard Local Chat has no key and uses global. Per-key `mode: off` is the per-key kill switch (docs:427), no restart.
- `onGuardFailure`: `fail_closed` (default) or `fail_open` (docs:377, :417-423). It only covers runtime guard failures (rescan/round trip). A policy that cannot be loaded still rejects with 500 (docs:405); `fail_open` does not change that.
- `systemHint` stays always-on (not a setting in this phase); docs say so.
- `privacyFindingsDaily(day, apiKeyId, ruleId, category, action, count)`, PK on all but `count`; `privacyHeuristicPrefixes(prefix, count, lastSeenAt)`, prefix only, never values. Written inside `record_usage_and_detail` with `INSERT ... ON CONFLICT DO UPDATE` (docs:515-518). The Findings tab reads only these tables.
- Retention: a periodic job like the pricing scheduler (`usage/catalog_sync.rs`), deletes `privacyFindingsDaily` rows older than 90 days.
- Settings keeps a short link to the Privacy page; the privacy card itself moves.
- Charts follow the `dataviz` skill and DESIGN.md.
- UI follows the approved mockups `.grimoire/mockups/privacy-page.html` and `api-key-modal.html` (look and content only; build with the real components; delete the mockups after T12). Colors: block = danger, redact = accent, log only = slate; placeholders shown as `<RTX_EMAIL_1>`; heuristic prefixes show prefix only.
**Out of scope:** opt-in debug table (24 h TTL, docs:519), loose placeholder matching (docs:446, :561), `X-Routrix-Redactions` header, NER (phase 5), component catalog rules.
**Security:**
- Per-key policy is admin input: same validation and limits as global; values never echoed in errors or logs.
- Aggregates store ids, categories, counts and prefixes only. Prefix extraction must cap length and never keep the random part (test).
- `fail_open` sends the original only on a guard failure and only if the policy says so; it is logged.
- Import of v2–v8 bundles sets `privacyPolicy` to NULL; a v9 bundle with an invalid per-key policy is rejected with a field error.
**Created:** 2026-12-23 (WIB)
**Updated:** 2026-12-23 (WIB)

## Tasks

### [x] T1. Schema v9: per-key policy column and aggregate tables

- Waits on: none · CODER: native
- Files: shared/db_core/mod.rs (SCHEMA_VERSION 9), migrations.rs (v9 block before the version write; move the block into a new `migrations_v9.rs` if migrations.rs would pass ~300), settings/export_repo.rs + import_repo.rs (apiKeys `privacyPolicy`, one-line hooks into a new helper module), db_tests/migrations_v9_tests.rs (new)
- Test: fresh DB and v8 DB migrate to v9; export → import round trip keeps a per-key policy; v2–v8 bundles import with NULL; invalid per-key policy in a v9 bundle -> field error; tables and PKs exist
- Verify: `cargo test -p server migrations` and `cargo test -p server import` -> pass

### [x] T2. Policy split and `onGuardFailure`

- Waits on: none · CODER: native
- Files: features/privacy/policy.rs (286 lines: split first, e.g. policy/{mod,validate,actions}.rs), privacy_gate.rs (guard failure path), settings API types, tests (new file)
- Behavior: `onGuardFailure` `fail_closed` (default) | `fail_open`; old configs load as `fail_closed`; `fail_open` sends the original on a guard failure and logs it; policy load failure still 500.
- Test: both values on a forced guard failure (non-stream and stream); default is fail_closed; invalid value -> 400 field error
- Verify: `make test-rust` -> pass

### [x] T3. Per-key policy in the gateway

- Waits on: T1, T2 · CODER: native
- Files: keys/repo.rs + db_core/models.rs (`ApiKeyAccessRecord.privacy_policy`, one-line changes), gateway/executor.rs (pass the key to `scan_request_privacy`), gateway/executor/privacy_gate.rs, shared/http/state/privacy.rs (resolve: global policy with the key override fields applied (allowlist and custom rules stay global); parsed per-key policies cached by key id + version, invalidated on key update), privacy cache version includes the resolved policy
- Test: key with override uses it (redact vs global block, and per-key `off`); key without override uses global; editing a key policy applies on the next request without restart; invalid stored per-key policy -> 500 like global (not cached); Local Chat uses global
- Verify: `make test-rust` -> pass

### [x] T4. Keys API for the per-key policy

- Waits on: T3 · CODER: native
- Files: keys/handlers.rs (+ new keys/privacy_policy.rs helper), frontend api types (api-client.ts), api_tests/keys_privacy_policy_tests.rs (new)
- Behavior: GET key returns `privacyPolicy` (null = global; only the override fields: mode, categories, disabledRules, ruleActions, onGuardFailure); PATCH sets or clears it; allowlist/customRules in a key override -> 400; same validation and 400 shape as the global policy.
- Verify: `cargo test -p server keys` -> pass

### [x] T5. Findings rollup writes

- Waits on: T1 · CODER: native
- Files: features/privacy/rollup.rs (new: upsert daily findings + heuristic prefixes), usage/repo.rs (one call inside `record_usage_and_detail`), heuristic prefix extraction helper, tests (new file)
- Behavior: per finished request, one upsert per (day, key, rule, category, action); heuristic findings add their prefix (letters/`_`/`-` up to the first random chunk, capped length). Same transaction as usage; no SELECT-then-UPDATE.
- Test: counts add up across requests; prefix never contains the random part; rollback with usage; no write when there are no findings
- Verify: `make test-rust` -> pass

### [x] T6. Retention job

- Waits on: T5 · CODER: native
- Files: features/privacy/retention.rs (new), startup wiring (same pattern as `usage/catalog_sync.rs` scheduler), tests
- Behavior: daily delete of `privacyFindingsDaily` older than 90 days and heuristic prefixes not seen for 90 days; stops with the server.
- Test: old rows deleted, recent kept; job function runs without the scheduler in tests
- Verify: `cargo test -p server retention` -> pass

### [x] T7. Findings API

- Waits on: T5 · CODER: native
- Files: features/privacy/findings_handlers.rs (new), findings_repo.rs (new), routes (`GET /api/privacy/findings?days=7|30|90`), api types, api_tests (new file)
- Behavior: totals per category, per rule, per API key (name), per day, and top heuristic prefixes; also 7-day count per custom rule id (for the Custom rules tab). Reads only the aggregate tables. Auth like other dashboard APIs.
- Verify: `cargo test -p server findings` -> pass

### [x] T8. Privacy page shell and move the Settings card

- Waits on: T2 · CODER: native
- Files: routes.rs (`/dashboard/privacy`), frontend route + page (features/privacy-page/… or settings feature, follow existing feature layout), dashboard/logic/shell.ts nav item (+ nav count test in tests/feature-logic.test.ts), Settings page: replace the card with a link; tabs: Policy, Custom rules, Test text, Findings (Findings placeholder until T11)
- Behavior: no change in what the moved parts do; existing privacy Playwright specs updated only for the new URL/location.
- Verify: `npm run check`, `npm run test:unit`, `npm run build`, privacy Playwright -> pass

### [x] T9. Policy tab: ruleActions and onGuardFailure UI

- Waits on: T8 · CODER: native
- Files: new Policy tab components + logic (ruleActions editor: rule id + action; onGuardFailure select with a short warning for fail_open), tests
- Verify: unit + Playwright (set ruleActions and onGuardFailure, save, reload shows them) -> pass

### [x] T10. Custom rules tab: 7-day counts and JSON import/export

- Waits on: T7, T8 · CODER: native
- Files: Custom rules tab components + logic (export downloads JSON of rules; import validates with the same client checks and shows per-rule errors before replacing; finding count column from T7)
- Verify: unit (import validation, round trip) + Playwright -> pass

### [x] T11. Findings tab

- Waits on: T7, T8 · CODER: native
- Files: Findings tab components + logic (range select 7/30/90 days; charts per category, per rule, per API key; heuristic prefix list with "Make custom rule" using the existing draft flow); follow the `dataviz` skill and DESIGN.md
- Verify: unit (data shaping) + Playwright (fixture data renders, Make custom rule opens the prefilled dialog, no overflow at 390 px and 1440 px) -> pass

### [x] T12. API key modal override

- Waits on: T4, T8 · CODER: native
- Files: features/keys/ui (modal: "Use global" or "Override" with the Policy editor reused from T9 in a compact form), keys logic/state, tests
- Verify: unit + Playwright (set override, save, reload; switch back to global clears it) -> pass

### [x] T13. Catalog label in Usage

- Waits on: none · CODER: native
- Files: usage request detail privacy view (findings keys are `<category>:<rule>`; show "Catalog · <id>" for `catalog-` rules using the helper from 3b), tests
- Verify: unit + usage privacy Playwright -> pass

### [x] T14. Stream-restore backslash limit (repro first)

- Waits on: none · CODER: native
- Files: features/privacy/stream_restore/hold.rs and its tests
- Behavior: write a failing test for a placeholder split by a backslash run longer than the 40-byte hold window. If it fails, fix it (bounded hold, no unbounded buffering). If it already passes (escape_tests.rs:182-224 may cover it), keep the test and close the item in progress.md and docs.
- Verify: `cargo test -p server stream_restore` -> pass

### [x] T15. Catalog filters with `fragment_raw`

- Waits on: none · CODER: native
- Files: catalog/expr (FindingCtx gets `fragment_raw` = scanned text and match offsets; string slicing with bounds that never panic), catalog/detect.rs, expr tests, suite tests
- Behavior: box-api-access-token, generic-password, github-legacy-oauth-client-id, github-legacy-oauth-client-secret parse and run their filters; generic-api-key only if its `map` closure is also supported cleanly, else stays log_only (named). Update the pinned unsupported list and suite exceptions.
- Decision (2026-12-24, user chose A): filters now run, but generic-password and the two github-legacy-oauth rules stay log_only as named exceptions, because the optional-component rule (prepare.rs `has_components || skip_report`) keeps them log_only. That rule is not changed.
- Test: `parses_every_catalog_filter` list shrinks; suite Match still 906/906; no new NoMatch hits; `eval_never_panics` covers slicing out of range
- Verify: `cargo test -p server catalog` and `make test-rust` -> pass

### [x] T16. Cleanup: EvalError warning and e2e port

- Waits on: none · CODER: native
- Files: catalog/expr/eval.rs (use or drop the unused field), Makefile + playwright configs + e2e runner scripts + provision_test_auth origin (one env var, e.g. `ROUTRIX_E2E_PORT`, default 20127, used everywhere)
- Verify: `cargo build -p server` with 0 warnings from privacy; `ROUTRIX_E2E_PORT=<free port> make test-e2e` -> pass while the dev server holds 20127

### [x] T17. Docs

- Waits on: T1–T16 · CODER: native
- Files: docs/privacy-firewall.md (per-key policy, onGuardFailure, Privacy page tabs, aggregate tables and retention, findings API, systemHint stays on, leftovers closed, roadmap 4 done), README if it lists dashboard pages
- Verify: reviewer reads the diff against T1–T16

### [x] T18. Close-out (main)

- Waits on: T17 · CODER: main
- Files: .grimoire/progress.md, this plan (status done, results, named exceptions)

## Final check (main)

`make test-rust` twice, `make test-e2e` (via `ROUTRIX_E2E_PORT` if 20127 is busy), `npm run test:unit`, `npm run check`, `npm run build`, `cargo deny check`, `cargo build --locked`. Files ≤ ~300 lines, functions ≤ ~50, exceptions named.

## Review focus

- Per-key resolution: wrong policy applied to a key (T3), stale cache after edit (T3).
- Migration and import compatibility v2–v9 (T1).
- No values in aggregates, logs or errors (T5, T7).
- `fail_open` scope: only guard failures (T2).
- Moved UI keeps behavior (T8).

## Results (2026-12-24)

All tasks done. Final check passed: `make test-rust` 2x 1675/0, e2e via ROUTRIX_E2E_PORT ok, unit 219, check 0 errors, build, cargo deny, build --locked.
Named exceptions: keys/repo.rs 395 lines (T3/T4 load + set privacy policy); generic-password, github-legacy-oauth-client-id/-secret and generic-api-key stay log_only (T15, option A); T4 uses the existing PUT route, not PATCH.

### [x] T19. Privacy page layout matches the approved mockup (follow-up, 2026-12-24)

- CODER: native · UI only, no behavior change
- Why: T8 reused the old PrivacyFirewallCard inside the page, so Policy, Custom rules and Test text keep the old card wrapper, a ~690 px column and the old list layout.
- Reference: mockup screenshots in the session scratchpad (`mockups/privacy-page{,-custom,-test}-{1440,375}.png`); current UI in `ui-shots/`.
- Behavior: tabs at page level (no "Privacy Firewall" wrapper card, no duplicate title); full content width; Policy split into section cards (Mode preset with warning banner, Category actions with locked credential row, Rule controls with disabled rules + allowlist + per-rule actions, If a safety check fails); preset cards fit without broken words; Custom rules as a table (ID, keywords, regex, category, action, enabled, findings 7d) with Import/Export/Add in the card header, cards under 640 px; Test text in a full-width card; save bar in its own card, sticky at the bottom while there are unsaved changes.
- Verify: check, unit, build, privacy Playwright; screenshots at 1440 and 375 compared with the mockup; grimoire ui-design review.
