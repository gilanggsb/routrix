<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Split oversized files from the privacy firewall branch

_Run or resume: read `references/plan-execute.md`._

**Goal:** Bring the files this branch made or grew back under the Grimoire size rule (file ~300 lines, function ~50 lines) without changing behavior, and fix the Usage table overflow, before the PR to `development`.
**Branch:** feat/privacy-firewall-phase2 (user chose to stay on this branch)
**Commits:** one per task (`R<n>: <summary>`, `F1: <summary>`), no push
**Approach:** Split each file by job into sibling modules (Rust) or files (TS/Svelte), re-export from the old path so callers do not change. Long functions are split into named helpers. Rejected: one big refactor commit (hard to review and to revert).
**Assumptions:**
- No project lint limits exist (no clippy.toml, eslint max-lines), so Grimoire MUST 12 applies.
- Scope is what this branch added. Pre-existing code in a touched file is split only when it sits in the same file we must split; pre-existing long test blocks in `feature-logic.test.ts` (providers/keys, chat playground, default password) stay as is.
- Split points per file: `.agent/refactor-map-explore.md` (local, not committed). Each task-runner reads its section.
**Out of scope:** behavior changes, renames of public items, new dependencies, `api.rs`, `keys/repo.rs`, `UsagePage.css` size (only the overflow rule changes).
**Security:** none: no logic change. Privacy guards, redaction, and restore code move but keep the same order of checks; covered by the existing tests in each task.
**Created:** 2026-12-22 16:10 (WIB)
**Updated:** 2026-12-22 16:10 (WIB)

## Rules for every R task

- Behavior-preserving (grimoire-refactor MUST 1–8). Existing tests are moved verbatim, never edited in meaning: same names, same assertions.
- Public surface unchanged: callers outside the split file compile without edits (re-export from the old module path where needed). Visibility may widen only to `pub(super)`/`pub(crate)` inside the same feature.
- Each new file ≤ ~300 lines, each prod function ≤ ~50 lines. If a file cannot get under 300 without an artificial cut, stop at the nearest clean job boundary and report it.
- Verify after each task, the subset named in the task, plus `cargo check -p server` / `npm run check` as fits.

## Tasks

### [x] F1. Usage tables scroll inside their card

- Waits on: none
- CODER: native
- Files: frontend/web/src/features/usage/ui/UsagePage.css (edit)
- Change: delete the `@media (min-width: 1020px)` block that sets `.history-table-wrap, .details-table-wrap { overflow-x: visible }` (~line 1531), so the shared `.rx-table-wrap { overflow-x: auto }` applies.
- Test: Playwright usage/privacy specs still pass; add a check that the details table wrapper's scrollWidth overflow stays inside the card (wrapper `overflow-x` computed = `auto`) at 1280px width.
- Verify: `npm run check`, `npm run build`, privacy Playwright config -> pass

### [x] R1. Frontend unit tests split

- Waits on: none
- CODER: native
- Files: frontend/web/tests/feature-logic.test.ts (edit), new frontend/web/tests/privacy-logic.test.ts, frontend/web/tests/usage-detail-logic.test.ts (new), package.json test:unit list, playwright.config.ts testIgnore
- Change: move the blocks this branch added (privacy firewall pure logic, request detail / response summary, privacy chip) to new files. Split the 182-line "privacy firewall pure logic" block into describe blocks by job.
- Verify: `npm run test:unit` -> same test count as before (111), all pass; Playwright default run does not pick up the new unit files.

### [x] R2. Privacy Playwright spec split

- Waits on: R1
- CODER: native
- Files: frontend/web/tests/privacy-firewall-ui.spec.ts (edit), new spec files by area (card/policy, custom rules, test text, usage badge), shared mock helper file, privacy-firewall-playwright.config.ts testMatch
- Verify: privacy Playwright config -> same test count (9 + F1 check), all pass

### [x] R3. Frontend privacy logic and components

- Waits on: R2
- CODER: native
- Files: settings/logic/privacy-pure.ts (632, split by job into files under settings/logic/, keep privacy-pure.ts as a barrel re-export), settings/ui/PrivacyFirewallCard.svelte (411), settings/ui/CustomRulesEditor.svelte (333), usage/ui/RequestDetailsPanel.svelte (340)
- Change: extract named child components (e.g. category action list, rule dialog, privacy chip) and move logic out of components into logic files.
- Verify: `npm run test:unit`, `npm run check`, `npm run build`, privacy Playwright -> pass

### [x] R4. ProductionState split

- Waits on: none
- CODER: native
- Files: apps/server/src/shared/http/state.rs (468) -> state.rs + sibling modules for privacy policy cache and known-credentials cache (separate `impl ProductionState` blocks)
- Verify: `cargo check -p server`, `make test-rust` -> pass

### [x] R5. Privacy core: mod, redact, pii

- Waits on: R4
- CODER: native
- Files: features/privacy/mod.rs (406), redact.rs (365), pii.rs (303); split `run_pipeline` (52)
- Verify: `cargo test -p server privacy` and `make test-rust` -> pass, same test count

### [x] R6. Privacy stream restore, adapters, custom rules

- Waits on: R5
- CODER: native
- Files: features/privacy/stream_restore.rs (433), stream_adapters.rs (323, `slots` 51), custom_rules.rs (316, `parse_rule` 65)
- Edge cases: `HoldBuffer`, `MAX_HELD_BYTES` imported by tests: paths keep resolving.
- Verify: `cargo test -p server privacy` -> pass, same count

### [x] R7. Privacy unit tests split

- Waits on: R6
- CODER: native
- Files: features/privacy/stream_restore_tests.rs (1900), redact_tests.rs (545) -> test files per topic with a shared helper module
- Verify: `cargo test -p server privacy` -> same test count, all pass

### [x] R8. Privacy gateway API tests split

- Waits on: R7
- CODER: native
- Files: api_tests/privacy_gateway_tests.rs (2032) -> files per topic (block, redact/restore non-stream, stream, combo, response meta) + shared fixtures; split `provider_stream` helper (128)
- Verify: `make test-rust` -> same test count, all pass

### [x] R9. Translate tests split

- Waits on: R8
- CODER: native
- Files: gateway/translate/tests.rs (1243) -> move the tests this branch added into sibling test files; split the 164- and 149-line tests only if this branch wrote them
- Verify: `cargo test -p server translate` -> same count, all pass

### [x] R10. Translate SSE-to-client split

- Waits on: R9
- CODER: native
- Files: gateway/translate/sse_to_client.rs (896), translate/mod.rs (307, `extract_usage_tokens_with_cached` 63); split `render_json_as_sse_frames` (70)
- Verify: `cargo test -p server translate`, `make test-rust` -> pass

### [x] R11. Executor split

- Waits on: R10
- CODER: native
- Files: gateway/executor.rs (695), gateway/executor_io.rs (683); split `finish_successful_candidate` (139), `execute_gateway_chat` (108), `dispatch_candidate` (87), `record_client_error_detail` (80), `classify_upstream_status` (61)
- Edge cases: order of side effects (privacy scan, guard, request log write, fallback decision) stays the same.
- Verify: `make test-rust` -> pass, twice

### [x] R12. Streaming split

- Waits on: R11
- CODER: native
- Files: gateway/streaming.rs (955): move the inline tests module (≈400 lines) to `streaming_tests.rs`, split `stream_gateway_response` (130) into named steps
- Edge cases: stream end, error mid-stream, privacy comment on failed streams: same frames in same order.
- Verify: `make test-rust` -> pass, twice

## Final check (main)

- `make test-rust` twice, `npm run test:unit`, `npm run check`, `npm run build`, privacy Playwright.
- Line count report: every listed file ≤ ~300, prod functions ≤ ~50, with any exceptions named.

### [x] R13. Last long functions (found in the final check)

- CODER: native
- Files: gateway/executor.rs (`execute_gateway_chat` 60 -> ~47), privacy/rules.rs (`dedupe_findings` 66 -> 15), privacy/handlers.rs (`privacy_scan_route` 53 -> ~43)
- Verify: make test-rust -> 1133 passed, 0 failed, 2 ignored

## Result and named exceptions

- Final check: make test-rust 1133 passed, 0 failed, 2 ignored (after R12 twice, after R13 once); unit 111; check 0; build ok; privacy Playwright 10/10.
- Files still over ~300 lines, all over the limit on `development` already, with small growth from this branch (left as is, refactor MUST 1 / Out of scope):
  - frontend/web/src/features/usage/ui/UsagePage.css 1734 (1719 on development)
  - apps/server/src/features/gateway/translate/tests.rs 519 (513): pre-existing tests stay in place (R9)
  - apps/server/src/api.rs 397 (383)
  - apps/server/src/features/keys/repo.rs 371 (362)
  - apps/server/src/shared/http/state.rs 352 (345)
- Prod functions still over ~50 lines: `database_import_route` in settings/handlers.rs (~62; ~60 on development, branch added 2 lines). Test functions over 50 lines that predate this branch or would need new test names to split (e.g. `render_from_normalized_matches_translate_request`) are left as is.

## Review focus

- Moved tests changed meaning or got dropped: covered by "same test count" in each Verify.
- Side-effect order in executor/streaming: R11, R12.
- Rust `super::` paths and visibility widening beyond the feature: R6–R12 reviews.
