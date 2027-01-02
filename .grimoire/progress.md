<!-- task-log
git: true
max-completed: 5
prune-to: summary
-->
## Done: Detail Probe Model

**Completed:** 2027-01-02 (WIB) | **Branch:** `feat/probe-details`
**Plan:** `.grimoire/plans/20270102-02-probe-details.md`
**Summary:** Ranking jadi accordion per round, drawer How it works, dan drawer detail per question (`GET /api/probe/runs/{id}/samples/{index}`). CODER agy.
**Evidence:** `cargo test -p server` (1083 passed lib, 3 ignored), `npm run check` (0 errors), `npm run test:unit` (436 passed), `npm run build`, probe Playwright (11 passed). Belum dites ke backend asli.

## Done: Probe run macet di "Checking the model"

**Started:** 2027-01-02 06:25 (WIB) | **Completed:** 2027-01-02 06:50 (WIB) | **Branch:** `fix/probe-stream-stuck`
**Plan:** `.grimoire/plans/20270102-01-probe-stream-stuck.md`
**Summary:** Sampel selesai begitu angka cukup, tidak menunggu stream ditutup; round tanpa probability tidak lagi tampil `0%`.
**Evidence:** `cargo test -p server` (semua lolos, 3 ignored), `npm run check` (0 errors), `npm run test:unit` (436 passed), `npm run build`, probe Playwright (7 passed).

## Done: Redesign tab Run Probe

**Started:** 2027-01-01 23:40 (WIB) | **Completed:** 2027-01-01 23:59 (WIB) | **Branch:** `feat/probe-run-redesign`
**Plan:** `.grimoire/plans/20270101-01-probe-run-redesign.md`
**Summary:** Run Probe jadi form 3 langkah; hasil jadi 2 card (`ProbeResultView.svelte`) dengan kalimat penjelas, Re-run, dan Probe Another. CODER agy.
**Evidence:** `npm run check` (0 errors), `npm run test:unit` (436 passed), `npm run build` (exit 0), `probe-ui.spec.ts` (6 passed, 1440 dan 375).

### Decisions

- Ruling: `unverifiable` menulis "No model to compare with" - ikut mockup yang disetujui - teks saja, murah diubah (2027-01-01)
- Ruling: T3 memperbaiki race `resetRun()` dari review T1 - Probe Another bisa memunculkan lagi run lama - tambahan kecil di state (2027-01-01)

## Planned: Probe Model

**Started:** 2026-12-31 14:30 (WIB) | **Branch:** `feat/probe-model`
**Plan:** `.grimoire/plans/20261231-01-probe-model.md`
**Next:** T1 setelah Gilang menyetujui plan dan mekanisme testing

## Done: Trim heap saat gateway idle

**Started:** 2027-01-01 05:55 (WIB) | **Completed:** 2027-01-01 06:25 (WIB) | **Branch:** `perf/idle-heap-trim`
**Plan:** `.grimoire/plans/20270101-01-idle-heap-trim.md`
**Summary:** Added a background task (`features/monitoring/heap_trim.rs`) that runs `malloc_trim` after 30 s without provider requests, or about every 10 minutes under constant traffic, and logs RSS before/after. Docs updated.
**Evidence:** `cargo fmt --check` clean, `cargo clippy --workspace --all-targets -- -D warnings` clean, `cargo test --workspace` 0 failed. Linux container with a fake provider: RSS 75 s after the third burst 30 MB with trim, 74 MB without. Not yet confirmed on the VPS.

## Done: Auto-prefix singkat untuk Provider Node & Add Connection

**Started:** 2026-12-31 10:35 (WIB) | **Completed:** 2026-12-31 10:50 (WIB) | **Branch:** `feat/provider-models-bulk-delete`
**Plan:** `.grimoire/plans/20261231-02-auto-provider-prefix.md`
**Summary:** Added identical short auto-prefix generators in Rust (`prefix.rs`) and TypeScript (`providers-pure.ts`) that drop generic words (`router`, `api`, `proxy`, `gateway`, `cloud`, `ai`, `node`, `provider`, `compatible`, `service`, `server`), shorten multi-word names (`Weize Router` → `weize`, `Weize Router Premium` → `weize-prem`), and deduplicate case-insensitively with `-2`/`-3`; auto-assigned unique prefixes on `POST/PUT /api/provider-nodes` when blank and added atomic first-connection `prefix` support + legacy UUID node auto-assign on `POST /api/providers`; added live auto-prefix preview and inline validation to `ProviderNodeForm` and editable pre-filled first-connection `Model prefix` (read-only on 2nd+ connection/edit) to `ProviderConnectionForm`, plus `DESIGN.md` and E2E updates.
**Evidence:** `cargo fmt --check` (0 diffs), `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` (0 warnings), `cargo test -p server --lib --offline --locked auto_prefix` (1 passed), `cargo test -p server --lib --offline --locked model_meta` (8 passed), `npm --prefix frontend/web run check` (0 errors, 0 warnings), `npm --prefix frontend/web run test:unit` (432 passed), `npm --prefix frontend/web run build` (exit 0), `ROUTRIX_E2E_PORT=20327 npm --prefix frontend/web run test:e2e:dashboard` (11 passed).

## Done: Bulk delete model, cleanup referensi, warning, & family group

**Started:** 2026-12-31 09:26 (WIB) | **Completed:** 2026-12-31 10:05 (WIB) | **Branch:** `feat/provider-models-bulk-delete`
**Plan:** `.grimoire/plans/20261231-01-provider-models-bulk-delete.md`
**Summary:** Grouped model families dynamically as `Claude, GPT, Gemini, DeepSeek, GLM, Kimi, Others` (T1); added atomic SQLite `delete_aliases_bulk` + `POST /api/models/alias/bulk-delete` with optional cycle-safe alias/combo cleanup (T2); added frontend bulk-delete API client, action, state, and reference/missing-model helpers (T3); implemented click-to-select bulk delete, 2-line ellipsis test status layout, fixed-width actions, sticky `.models-foot`, and confirmation `ModalDialog` with default-unchecked cleanup option in `ModelsPanel` (T4); added compact `--rx-warning` missing-model badges and non-blocking inline warnings in Combo/Alias rows and modals (T5); updated `DESIGN.md` and removed temporary mockup.
**Evidence:** `cargo fmt --check` (0 diffs), `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` (0 warnings), `cargo test --workspace --offline --locked` (1063 lib + 28 main + 18 integration passed, 0 failed), `npm --prefix frontend/web run check` (0 errors, 0 warnings), `npm --prefix frontend/web run test:unit` (428 passed), `npm --prefix frontend/web run build` (exit 0), `ROUTRIX_E2E_PORT=20327 npm --prefix frontend/web run test:e2e:dashboard` (10 passed), `ROUTRIX_E2E_PORT=20327 npm --prefix frontend/web run test:e2e -- tests/models-missing-warning.spec.ts` (2 passed).

## Done: Settings General — Chat Permissions & Gateway Defaults

**Started:** 2026-12-30 15:00 (WIB) | **Completed:** 2026-12-30 15:21 (WIB) | **Branch:** `feat/settings-general-defaults`
**Plan:** `.grimoire/plans/20261230-04-settings-general-permissions-and-defaults.md`
**Summary:** Centralized `Chat Assistant Permissions` (`chatUsageAccess` & `chatPrivacyAccess`) into Settings `General` (`ChatPermissionsSection.svelte`, removed from `UsagePage` & `PrivacyPage`) and added `Gateway Routing Defaults` (`upstreamHandshakeTimeoutSecs` `10..=300` default `60`, `upstreamIdleTimeoutSecs` `15..=600` default `120`) in Rust `settings` + `StreamLimits` + `SettingsConfigCard`, plus `DESIGN.md` and E2E updates.
**Evidence:** `cargo test --manifest-path Cargo.toml settings` (18 + 2 passed), `npm run check` (0 errors, 0 warnings), `npm run test:unit` (423 passed), `npm run build` (exit 0), `settings-revamp-ui.spec.ts` (2 passed at 375px & 1440px).

## Done: Settings Revamp & Global Success Toast

**Started:** 2026-12-30 14:10 (WIB) | **Completed:** 2026-12-30 14:39 (WIB) | **Branch:** `feat/settings-revamp-success-toast`
**Plan:** `.grimoire/plans/20261230-03-settings-revamp-and-success-toast.md`
**Summary:** Revamped `/dashboard/settings` into a 3-tab Precision Rows layout (`General`, `Data & Sync`, `Security & System`) with zero bento boxes, uniform `14rem` right-aligned controls, padded `<select>` chevrons, `UpdateCard` in `Security & System`, `Advanced JSON` in a side drawer, unified `ModalDialog` confirmations for `Off`/`Clear`/`Import`/`Restart`, unsaved draft preservation, and skeleton loading; added shared `SuccessToast` (auto-dismiss 4.5s + `X`) across all dashboard pages and updated `DESIGN.md`.
**Evidence:** `npm run check` (0 errors, 0 warnings), `npm run test:unit` (423 passed), `npm run build` (exit 0), `success-toast.spec.ts` (1 passed), `settings-revamp-ui.spec.ts` (2 passed at 375px & 1440px).

## Done: CI PR lebih cepat

**Completed:** 2026-12-29 (WIB) | **Started:** 2026-12-29 20:45 WIB | **Branch:** `ci/faster-pr-checks`
**Summary:** Only `development`/`main` write CI caches, new `warm-cache` job, `rust` and `e2e` split into two parallel jobs each. actionlint clean; Rust 2193 passed, e2e 111 + 8 + 4 passed. Plan: `.grimoire/plans/20261229-02-faster-pr-checks.md`.
Not measured yet: PR wall time on GitHub. Measure 3 PR runs after the merge to `development` fills the caches.

## Done: Gateway image support

**Started:** 2026-12-24 21:40 (WIB) | **Branch:** `feat/gateway-image-support`
**Plan:** `.grimoire/plans/20261224-01-gateway-image-support.md`
**Completed:** 2026-12-25 (WIB). T1-T11 done; live check passed on chat, messages, responses; clippy -D warnings clean; make test-rust exit 0.

### Decisions

- Ruling: vision table lives in shared/http/model_caps.rs; text-only list also has text-embedding and qwen*coder; placeholder text joins the neighbour text with no separator - matches existing text-join rule - cost if wrong: one-line tweak (2026-12-24)
- Ruling: nginx serves import and gateway in one block, so nginx is 128m and the 32 MiB import cap is enforced only in the app - user kept import at 32 MiB - cost if wrong: none, app still returns 413 (2026-12-24)
- Ruling: privacy blocking path moves the request into spawn_blocking (no clone) - avoids copying image data - cost if wrong: small revert (2026-12-24)
- Ruling: count_tokens = (raw body chars minus image payload)/4 + 1000 per image; Responses file_id images count 0 - keeps old text counts identical - cost if wrong: estimate tweak (2026-12-24)
- Ruling: chat assistant tool_calls + images: moved images wait until the tool-message run ends - never split tool_calls from replies - cost if wrong: reorder in one renderer (2026-12-24)
- Ruling: Claude moved images merge into the next user turn after its tool_result blocks - keeps strict alternation - cost if wrong: small renderer change (2026-12-24)
- Ruling: image-only assistant renders "[image moved to next user turn]" - Claude rejects empty assistant text - cost if wrong: text tweak (2026-12-24)
- Ruling: `detail` dropped for Claude, kept for chat/Responses - Claude has no such field - cost if wrong: none (2026-12-24)
- Ruling: malformed image input returns the existing generic InvalidInput 400 body, and `extract_parts` returns `Result` - the executor maps all parse errors to one message - cost if wrong: a clearer per-error message later (2026-12-24)
## Done: Toast untuk error tindakan dashboard

**Completed:** 2026-12-24 14:40 (WIB) | **Started:** 2026-12-24 13:38 (WIB) | **Branch:** `feat/error-toast`
**Plan:** `.grimoire/plans/20261223-02-error-toast.md`
**Summary:** Restarted cleanly after stashing prior T1 attempt; completed T1–T3 plus user-approved follow-up migrating `SettingsPage` without auto-commit. Built page-owned reusable `ErrorToast.svelte` + `DashboardShell.css` rules + `DESIGN.md` update (T1), migrated top-level action/load errors on `ProvidersPage`, `KeysPage`, `ModelsPage`, `ProxyPoolsPage` while preserving notices and inline modal errors (T2), migrated `ConsoleLogPage` with `loadError || ui.errorMsg` priority, targeted dismiss (`pickConsoleError`/`dismissConsoleError`), and SSE unmount cleanup (T3), and migrated `SettingsPage` by isolating `backupUi` for Export/Import modals (promoting import success notice to page `StatusBanner`).
**Evidence:**
- Red-first runs recorded before each task: T1 (13/14 failed), T2 (3/3 failed), T3 (unit export red + Playwright 1/1 failed), Settings follow-up (Playwright 1/1 failed on missing toast).
- Final checks: `npm run check` (`svelte-check found 0 errors and 0 warnings`), `npm run test:unit` (`177 passed, 0 failed`), `npm run build` (13 prerendered routes, `13 script and 1 style attribute hash(es)`), `npx playwright test --config tests/error-toast-playwright.config.ts` (`19 passed, 0 failed`), and `npx playwright test --config tests/privacy-firewall-playwright.config.ts` (`14 passed, 0 failed`). Earlier `npm run test:e2e:dashboard` passed `4/4` before the user started the dev server on port `20127`; re-run after Settings follow-up skipped (`canonical port unavailable`).
- Visually inspected rendered screenshots at `1440×900`, `375×750`, and `375×240`.

### Decisions

- Ruling: Fixed-to-flow viewport height threshold set at `<= 30rem` (`480px`) with `:has(.rx-error-toast)` clearance active only at `>= 30.0625rem` (`481px`), and toast `z-index: 35` (below `.rx-mobile-bar` `40`, drawer `50/55`, modal `60`) - guarantees sticky mobile bar, toast controls, and 44px bottom controls stay reachable/clickable from `160px` to `4000px` including `375×421/422` and `34px` safe-area inset without pushing desktop bottom controls off-screen - cost if wrong: one media-query value tweak in `DashboardShell.css` (2026-12-24).

## Done: Privacy firewall phase 4 (per-key policy, findings, Privacy page) + leftovers

**Completed:** 2026-12-24 | **Branch:** `feat/privacy-firewall-phase4` (from `development` fdac08e)
**Plan:** .grimoire/plans/20261223-02-privacy-firewall-phase4.md
**Evidence:**
- T1–T17 done, all native. Fix rounds: T3 1 (credential lock, field inheritance, tests), T5 1, T9 1 (mockup items), T11 1, T15 2 (user chose option A), T16 1 (e2e port env). Main fixes: T12 ruleActions snapshot, T13 color tokens, T9 dead getter.
- Suite after T15: Match 906/906, NoMatch 761/779 dropped (18 hits, 9 log_only rules).
- Final: `make test-rust` twice 1675 passed / 0 failed; `ROUTRIX_E2E_PORT=20193 make test-e2e` ok (66 + production auth + 4); `test:unit` 219; `npm run check` 0 errors; build ok; `cargo deny check` ok; `cargo build --locked` ok; `cargo build` 0 warnings.

**Open:**
- Fixed after close-out: PUT-to-gateway API test added; keys/repo.rs back to 365 lines; checkpoint "database is locked" race fixed (5/60 -> 0/60 under load); catalog_100kb bench measures thread CPU time (5/6 -> 0/64); mockups deleted. `make test-rust` 1677/0.
- monitoring_restart production_launcher_* not reproduced; left unchanged (see .grimoire/debug/2026-12-24-flaky-tests-under-load.md).

## Done: Privacy firewall phase 3b (Betterleaks catalog) + 3a leftovers

**Completed:** 2026-12-23 | **Branch:** `feat/privacy-firewall-phase3b` (from `development` after PR #27 and #28)
**Plan:** .grimoire/plans/20261222-04-privacy-firewall-phase3b.md
**Evidence:**
- T1–T15 done, all native; every task-runner review approved with 0 fix rounds (T9 had 1 round for a timing flake).
- Catalog: 509 rules, 459 filters + 1 global; 8 filters unsupported -> log_only. Suite: Match 906/906, NoMatch 755/779 dropped, 24 hits in 10 named log_only rules.
- Final: `make test-rust` twice 1543 passed / 0 failed, `cargo deny check` ok, `cargo build --locked` ok, `test:unit` 169 passed, `npm run check` 0 errors, build ok, privacy Playwright 14/14.
- Release bench: 100 KB ~3.5–4 ms, 1 MB ~34–69 ms, 32 MiB ~0.8–1.4 s.

**Open:**
- `make test-e2e` not run locally: port 20127 is held by the dev server.
- `monitoring_restart::production_launcher_restore_and_active_not_restored` failed once under load, passed 3/3 alone (from PR #28, not this branch).
- The vendored catalog holds upstream example Google keys; GitHub push protection may flag them on push.
- Phase 2 limit: a backslash run past the 40-byte hold window is released unrestored.

## Done: Fix the three Medium security audit findings

**Completed:** 2026-12-23 09:37 (WIB) | **Started:** 2026-12-23 | **Branch:** `fix/audit-medium`
**Plan:** .grimoire/plans/20261223-01-audit-medium-fixes.md
**Evidence:**
- T1 `224ed5f`, T2 `3a45b9d`, T3 `0c01984`, T4 `f6a3a93`: all native, each with new tests shown failing first.
- Final: default workspace 738 passed, `server/e2e-fixture` 739 passed (1 ignored in each), `cargo fmt` clean, `npm run check` clean, 161 frontend unit tests passed, `make test-e2e` exit 0.
- Not checked: the node and node-delete password dialogs by eye, and a dashboard password with non-Latin-1 characters.

### Decisions

- Ruling: a policy that cannot be loaded gives 500, not the 400/503 of other database errors - the client did nothing wrong and the auth text would mislead - a client that treats 500 differently sees another code (2026-12-23)
- Ruling: the v1 import gate accepts every schema from 2 to the current one, and the legacy JSON import seals proxy passwords - without this the schema bump rejects v7 exports and a legacy import breaks gateway reads - none known (2026-12-23)
- Ruling: node DELETE is checked too, and T4 handles it in the UI - deleting a node can uncover another destination for a linked key - one more password prompt in a rare case (2026-12-23)

### Open

- The legacy JSON import still stores other node and pool secrets (such as pool `password`) in plaintext, and `backups/legacy-db.json` keeps node and pool secrets in plaintext. Older than this plan.

## Done: Pindah provider saat error datang di dalam `200`

**Completed:** 2026-12-22 | **Branch:** `feat/live-monitoring-dashboard`
**Plan:** .grimoire/plans/20261222-02-fallback-on-200-errors.md
**Evidence:**
- T1 (native, direct): red first on two tests; a non-stream `200` that holds an error or cannot be read moves to the next candidate.
- T2 (native, task-runner): reviewer approved, 0 fix rounds; red run had 5 failures, one of them a wrong assert. A stream is held until its first content, at most 10 seconds or `max_event_bytes`, and only while another candidate remains.
- T3 (native, direct): tests only, no production change was needed, so no red run. The trace, console log, all-failed and cancelled cases are covered.
- Final: default workspace 464 passed, `server/e2e-fixture` 465 passed, `cargo fmt` clean. Not tried against a real provider.

**Open:** streamed tool calls from an OpenAI-format upstream are dropped for Claude and Responses clients (`translate/sse_to_client.rs`). This is older than this plan and was not changed.

## Done: Error streaming yang jelas dan batas response besar

**Completed:** 2026-12-22 11:49 +07:00 | **Started:** 2026-12-22 10:30 +07:00 | **Branch:** `feat/live-monitoring-dashboard`
**Plan:** .grimoire/plans/20261222-01-stream-error-transparency.md
**Evidence:**
- T1: red-first 9 MiB relayed stream returned 502; green `cargo fmt --all --check`, `cargo test --workspace --offline --locked`, and the same with `server/e2e-fixture`. Reviewer approved, 0 fix rounds.
- T2: red run had 13 failures; reviewer approved, 0 fix rounds. Main then fixed usage on a translated error frame (red `(502, 0)`, green `(502, 7)`). Default workspace 437 passed, `server/e2e-fixture` 438 passed, `cargo fmt --all --check` passed.
- T3: reviewer approved, 0 fix rounds. Default workspace 441 passed, `cargo fmt --all --check` passed, `npm run check` 0 errors, `test:unit` 108 passed. Browser check is left for the final run.
- T4: reviewer approved, 0 fix rounds. `npm run check` 0 errors, `test:unit` 115 passed, build passed, `test:e2e:dashboard` 2/2.
- Final: default workspace 441 passed, `server/e2e-fixture` 442 passed, `cargo fmt` clean, `npm run check` 0 errors, `test:unit` 115 passed, build passed. Error trace and Playground checked in a browser at 375px and 1440px.
- Playwright default config: 26 passed, 1 failed. `live-monitoring.spec.ts` needs `ROUTRIX_TEST_CREDENTIAL_PATH`. With credentials its UI checks pass, but its last console check fails on four `401` responses that come from auth calls before login; it passes when those are excluded. The spec was not changed.
- Follow-up: a 200 body that holds an upstream error is now a failure (`upstream_error` frame for streaming clients, 502 for non-stream clients). Red first on two tests; default workspace 443 passed, `server/e2e-fixture` 444 passed.
- Follow-up: the monitoring checkpoint now keeps model and provider names, TTFT and output tokens, so restored rows no longer show Unknown for them. Red first on two tests; default workspace 445 passed, `server/e2e-fixture` 446 passed.
- Follow-up: the context window max now comes from the synced models.dev catalog for the resolved model (`pricing_catalog` / `context_windows`), with the built-in list as fallback. The checkpoint also keeps context size, request and response sizes, chunks and token rate. Red first on three tests; default workspace 447 passed, `server/e2e-fixture` 448 passed, `npm run check`, `test:unit` 115 and build passed. Not checked in a browser or against the live catalog.
- Follow-up: the checkpoint also keeps API key labels, recognized client names and the provider of each attempt stage. The live catalog sync was confirmed in the dev database (`deepseek-v4.1-flash` = 1,048,576). Tests were updated with the change, without a red run; default workspace 447 passed, `server/e2e-fixture` 448 passed.
- Follow-up: the token rate now runs from the start of the current upstream attempt, not from the first content, so silent reasoning and buffered answers no longer show thousands of tok/s. Red first (25,559 tok/s in the fixture); default workspace 447 passed, `server/e2e-fixture` 448 passed, `npm run check`, `test:unit` 115 and build passed.
- Follow-up: request lists show active requests first, then the newest, and each row and the detail show the local start time (`startedAtMs`). Red first on three tests; default workspace 447 passed, `server/e2e-fixture` 448 passed, `npm run check`, `test:unit` 116 and build passed. Checked in a browser with mock data at 375px and 1440px.
- Follow-up: the context breakdown now reads Claude `system` and `tool_result` blocks, Responses `instructions` and `input` items, and Chat `tool_calls`; encoded media is not counted. Red first on three tests.
- Follow-up: the Playground has a Stop button. Text received so far stays in the thread as `(stopped)`; a stop before any text gives the prompt back. The Queue depth and Rate limit cards are gone because the server never measures them, and "Active requests" is now "Requests". Red first on one unit test; checked in a browser with mock data at 375px and 1440px.
- Follow-up: `live-monitoring.spec.ts` moved from the default Playwright config to the dashboard suite, which owns a credential, and it now accepts only `401` resource messages before sign-in. This replaces the "1 failed" line above.
- Checks for the three items: default workspace 450 passed, `server/e2e-fixture` 451 passed, `npm run check`, `test:unit` 117 and build passed; `test:e2e:dashboard` 3/3 and default Playwright 26/26, both run in a scratch copy on another port because the dev server held 20127.

### Decisions

- 2026-12-22: User approved the plan and chose the current branch, no new branch.
- 2026-12-22: User approved saving user-written model and provider names in the checkpoint. This replaces the privacy rule of plan 20261220-02 for those two names only; API key labels and client names stay off disk.
- 2026-12-22: User then approved saving API key labels and recognized client names too. Raw keys, headers and prompts stay off disk.
- Ruling: the 60s handshake and 120s idle limits also apply to non-stream gateway requests - they share one upstream call - cost if wrong: slower fallback for non-stream requests (2026-12-22)
- Ruling: a failed Playground turn keeps its partial text on screen until the next send and never enters the history - matches the existing failed prompt behaviour - cost if wrong: a small state change (2026-12-22)

## Done: Fix server self-exit after 4s shutdown timer bug

**Completed:** 2026-12-21 15:23 +07:00 | **Branch:** `feat/live-monitoring-dashboard` | **Case:** `.grimoire/debug/2026-12-21-server-exits-after-4s-timeout.md`
**Summary:** Fixed regression from `1da5a66` where `tokio::time::timeout(4s, &mut server)` wrapped the entire server lifetime, `shutdown_deadline` started at boot, and monitoring SSE streams were not cancelled on shutdown. Now `main.rs` starts the 5s drain timeout and 6s persistence-shutdown deadline only after `shutdown_signal()` fires, and signals `MonitoringTracker::signal_shutdown()` (`watch::Receiver<bool>`) to close `sse_coalesced_response` immediately. Rebuilt `target/debug/server` for `make dev`.
**Evidence:** Red-first `production_launcher_stays_alive_past_drain_timeout_and_accepts_login` failed with `Connection refused` after 5.2s; intermediate run exposed `sigint`/`sigterm` >5s without SSE cancel; final `cargo fmt --check`, `cargo build -p server`, `monitoring_restart` (11/11), default workspace (406/406), and `e2e-fixture` workspace (407/407) all passed.

Latest plan: .grimoire/plans/20261231-03-console-log-diagnostics.md (active)

## Active: Console Log pagination and Playground diagnostics

**Started:** 2026-12-31  (WIB)
**Goal:** Preserve Console Log investigation context and enable bounded, read-only Playground diagnostics.
**Plan:** .grimoire/plans/20261231-03-console-log-diagnostics.md
**Next:** T2. Paginate Console Log and reuse its details drawer

## Parked: Check for updates dan Update now

**Started:** 2026-12-29 21:59 (WIB) | **Branch:** `feat/in-app-update`
**Plan:** `.grimoire/plans/20261229-03-in-app-update.md`
**Next:** T6 uji nyata (update dan rollback di deployment kedua), setelah merge dan dua release bertanda tangan
**Status:** Parked by user approval on 2026-12-31; remains in progress, not done or abandoned.
**Evidence (2026-12-30):** `make test-rust` exit 0, `make test-unit` 431 passed, `make test-e2e` exit 0 di port 20327, `scripts/tests/*.sh` lulus di macOS. Belum terbukti: systemd, helper di Linux, signing di CI.

## Done: Live Monitoring Dashboard

## Done: Live Monitoring Dashboard — Persistence & Cleanup (Phase 1)

**Completed:** 2026-12-21 14:40 +07:00 | **Started:** 2026-12-20 18:27 +07:00 | **Branch:** `feat/live-monitoring-dashboard`
**Goal:** Restore bounded recent dashboard history after restart; the previous dashboard entry below is historical context for the same work.
**Plan:** .grimoire/plans/20261220-02-live-monitoring-persistence-cleanup.md
**Summary:** Completed T1–T7: bounded metadata-only checkpoint contract & expiry (T1), isolated SQLite storage + export/import protection (T2), single serialized persistence worker (T3), authenticated settings/history API & validation (T4), boot restore & bounded graceful shutdown (T5), Settings retention UI with Off/Clear confirmations, logical byte formatting, stale-overwrite fixes, and downtime gap rendering across chart/sparklines (T6), plus isolated 3-phase restart E2E (`monitoring-persistence.spec.ts` + `run-monitoring-persistence-e2e.mjs`), 375px/1440px screenshot inspection, DB/WAL measurements, and `README.md` documentation (T7).
**Evidence:**
- T6 red-first unit run failed on missing `formatMonitoringBytes` and `applyBucketGaps`; green `npm --prefix frontend/web run test:unit` (97/97), `npm --prefix frontend/web run check` (0 errors, 0 warnings), `npm --prefix frontend/web run build` (13 prerendered routes, `13 script and 1 style attribute hash(es) to build/csp-hashes.json`). Zero inline `<style>`/`style=` in touched Svelte files.
- Full Rust suite (`BypassSandbox: true` for loopback wire tests): `cargo fmt --check`, default workspace (`354` lib + `5` + `5` + `24` main + `2` compatibility_corpus + `10` monitoring_restart + `2` persistence_permissions + `1` provider_execution + `2` ssrf_transport = `405` passed, `0` failed), `e2e-fixture` workspace (`354` lib + `5` + `5` + `25` main + `2` + `10` + `2` + `1` + `2` = `406` passed, `0` failed). Pre-existing warning: `apps/server/src/bootstrap_tests.rs:2:30` unused import `Write as _`.
- Checkpoint measurements: `overwrites=1000 rows=1 logical before=1569 after=1569; DB/WAL before=[4096, 206032] after=[135168, 4120032] cleared=[135168, 4120032]` (`checkpoint_missed_ticks_and_interval_write_count` passed).
- T7 E2E (`BypassSandbox: true`): `node frontend/web/scripts/run-monitoring-persistence-e2e.mjs` passed all 3 phases across real server restarts (defaults, Off cancel, save `1m`/`72h`, General Settings doesn't overwrite, restore `1 / 100`, Clear cancel & confirm, stays `0 / 100` across restart, Off deletes checkpoint row while SSE stays active, zero console/CSP/page errors, zero horizontal overflow at `375px` & `1440px`). Visually inspected all 6 screenshots (`settings-retention`, `live-monitoring-overview`, `live-monitoring-off` at `375px` & `1440px`).
- `git diff --check` passed. `mockup/` preserved untracked.
- Not run: `npm --prefix frontend/web run test:e2e`, `test:e2e:production-auth`, and `test:e2e:dashboard` stopped at port `20127` preflight because port `20127` is occupied by an external process (left untouched).

### Decisions

- 2026-12-20: User-approved T4 seam ruling recorded: T4 owns route/policy tests through an injected private `PersistenceCoordinator` trait; T5 owns production startup/shutdown. Cost is confined to private state injection, test router construction, and focused API tests; no launcher or public API expansion.
- 2026-12-20: T4 scoped recovery added the three missing explicit API regressions: TTL decrease dispatch, clear preservation of active/billing state, and import policy validation before fake-coordinator dispatch. All focused monitoring settings tests passed 8/8; no launcher work, public API expansion, staging, or commit.
- 2026-12-20: T3 owns the reversible private coordinator with injected DB, tracker, health and time; T4 adapts authenticated endpoints and T5 wires the launcher. Narrow transaction helpers keep settings/import and checkpoint at one commit point. If the interface changes, only T3 tests and the private T4/T5 adapters need rework.
- 2026-12-21: Ruling: Kept `playwright.production.config.ts` untouched for `production-auth.spec.ts` and added `playwright.monitoring-persistence.config.ts` + `scripts/run-monitoring-persistence-e2e.mjs` (ephemeral free port) - avoids breaking existing production-auth E2E and lets real server restarts run cleanly even when port `20127` is externally occupied - cost if wrong is one extra config/runner file inside `frontend/web/`.
- 2026-12-21: Ruling: In T7 phase 2/3, asserted `recent.length === 0` (and `Recent requests: 0 / 100` after restart) rather than `checkpoint row === null` right after visiting `/dashboard/live-monitoring`, because visiting the page legitimately records one health sample flushed on graceful shutdown while `Off` deletes the row completely - matches the existing backend coordinator contract without modifying working Rust code.

### Log

- 2026-12-20 20:22: T3 revised ruling recorded: private coordinator owns injected DB/tracker/health/clock, bounded serialized command queue, and T4/T5 adapters remain downstream. Test-first compile-red was private-symbol scaffolding only; meaningful assertion-red then failed `checkpoint_missed_ticks_and_interval_write_count` (0 bytes after elapsed interval), followed by green focused persistence tests (6/6) and checkpoint suite (22/22). Final `cargo fmt --check` and `git diff --check` passed. No commit/staging; T3 remains unchecked. Caveat: production launcher and authenticated endpoint wiring are intentionally not implemented in T3.

- 2026-12-20 18:27: Parent recorded explicit user approval for Phase 1 T1–T7 on `feat/live-monitoring-dashboard` at `d0e57de3f0dec7ba22616f741f5014e9169b4292`. Tracked baseline clean; pre-existing untracked plan and five mockup files (preserve mockups). This execution covers T1 only; no staging or commit.
- 2026-12-20 18:27: Confirmed `DESIGN.md`, `frontend/web/src/app.css` and `SettingsPage.svelte` card and feedback patterns as T6 basis; no UI changes in T1.
- 2026-12-20 18:46: User explicitly approved revised T1 recovery from the partial tree at the same HEAD with an empty index. T1 only in this execution; no staging or commit.
- 2026-12-20 18:52: Checkpoint recovery: prior stub red 0 passed/3 failed; distinct compile-red had 12 errors (missing helpers/imports and timestamp conversions). After repair, first run 4 passed/1 failed because the new fixture expected 32 stages instead of the existing 31-stage limit. Final checkpoint 5/5; monitoring 34/34; workspace lib 329/329. Full serialized fixture 165,372 bytes at production cap and 4,272 bytes at a forced 4,284-byte cap.
- 2026-12-20 18:59: T1 independent review fix round 1: stale cutoffs no longer purge newer live rows; rollback still rejects future restored history. Count `other` at stream start/finish. Red 5 passed/2 failed; green checkpoint 7/7, monitoring 36/36. Full fixture 165,372 bytes; reduced cap 4,272 bytes at 4,284. T1 remains unchecked pending review.
- 2026-12-20 19:51: T2 revised recovery: diagnosed foreign revision deletion (decode-before-revision and oversized-row-as-missing paths), then added SQL-bounded CASE load, fixed-reason warnings, v1-only invalid/expiry deletion, unknown/oversized revision preservation, transaction-scoped read/revalidate/upsert, isolated export/import filters, and tests. Historical red runs preserved: 7 pass/6 fail, then 12 pass/1 fail before the last unstaged edit. Red current: `checkpoint_invalid_oversized_unknown_is_preserved` failed with row bytes 0 vs 1,048,599; green current checkpoint 15/15 and import 21/21. Measurement: logical before/after 1,569/1,569 bytes; physical DB before/after 4,096/135,168 and WAL 206,032/4,120,032; cleared physical DB/WAL 135,168/4,120,032. No physical shrink claimed. T2 remains unchecked; no T3/T4 wiring.

## In Progress: Live Monitoring Dashboard

**Started:** 2026-12-20 | **Branch:** `feat/live-monitoring-dashboard` | **Plan:** `.grimoire/plans/20261220-01-live-monitoring-dashboard.md`
**Baseline:** `4ce54d8` (working tree was clean before coordinator bookkeeping; user-approved untracked plan and `mockup/` are preserved untouched, and this progress entry is the intentional coordinator edit).
**Decisions:** User approved T1–T6, including expanded T2/T3 scope, null/Unavailable metrics without real sources, consistent anonymous labels, `ProductionState` started `Instant`, split modules, nav test updates, and production E2E config if feasible. Commits are allowed one per completed task; no push/merge.
**Progress:** Revised T1 was independently approved after red-first regressions and green validation (16 focused tests). Committed as `390b477` (`T1: add bounded monitoring collector and health probes`). T2 independently approved after two fix rounds and a 357-test workspace run; committed as `21641e7` (`T2: instrument gateway request lifecycle`). T3 independently approved and committed as `774b85c` (`T3: expose authenticated monitoring event stream`); 361 workspace tests passed. T4 review ruling: null byte/duration helpers return `Unknown`; `Unavailable` remains reserved for unsupported host/system metrics, while `contextWindowMax` null remains `Unknown`. Fix round 1 evidence: from `frontend/web`, red-first command `node --experimental-strip-types --test tests/live-monitoring.test.ts` against the original helpers produced `10 passed, 2 failed`; `formatBytes(null)` was actual `Unavailable`, expected `Unknown`, and `formatDuration(null)` was actual `Unavailable`, expected `Unknown`. After the approved helper/test update, the same command produced `12 passed, 0 failed`. Check command `npm --prefix frontend/web run check` produced `svelte-check found 0 errors and 0 warnings`. Preservation evidence: `git diff --cached --quiet` confirmed no staged changes; `git diff --check` passed; `mockup/` files were unchanged and not touched. The fix-round scoped edits were limited to `frontend/web/src/features/live-monitoring/logic/monitoring-pure.ts`, `frontend/web/tests/live-monitoring.test.ts`, and this progress record; the existing T4 plan documentation was preserved. Plan and mockup remain untracked; mockup unchanged.

Latest plan: .grimoire/plans/20261222-03-privacy-firewall-size-refactor.md (done)

## Done: Privacy firewall size refactor

**Plan:** .grimoire/plans/20261222-03-privacy-firewall-size-refactor.md
**Branch:** feat/privacy-firewall-phase2
**Next:** user pushes and opens the PR to `development`; then phase 3b on a new branch.

### Log
- 2026-12-22: F1 native, commit 87e1bdb: Usage tables scroll inside their card.
- 2026-12-22: R1–R12 native, commits dbf3957..4aa4ceb: files this branch made or grew split by job; tests moved verbatim.
- 2026-12-22: Final check: make test-rust x2 = 1133 passed, 0 failed, 2 ignored; unit 111; check 0; build ok; privacy Playwright 10/10.
- Still over 300 lines (pre-existing, small growth only): UsagePage.css, translate/tests.rs, api.rs, keys/repo.rs, shared/http/state.rs (352 vs 345).

## Done: Privacy firewall phase 3a

**Plan:** .grimoire/plans/20261222-02-privacy-firewall-phase3a.md
**Branch:** feat/privacy-firewall-phase2
**Next:** Phase 3b (Betterleaks catalog, tokenRatio/tiktoken, FilterExpr, 1,766-case suite, benchmark).

### Log
- 2026-12-22: T1 native, commit aa90b72: `secret` category and per-policy rule set.
- 2026-12-22: T2 native, commit fb3ddff: key-shape heuristic detector (`heuristic-key-shape`, never blocks).
- 2026-12-22: T3 native, commit 771a3a5: custom rules in the policy (strict save, lenient load).
- 2026-12-22: T4 native, commit c8ff910: `POST /api/privacy/scan` for test text.
- 2026-12-22: T5 native, commit 7ae2166: secret category, custom rules editor and Test text in the Settings card.
- 2026-12-22: T6 native: docs/privacy-firewall.md matches shipped behavior (committed with this entry). Known limit: keys with `-` or `_` inside the random part may be redacted only partly.

## Done: Privacy firewall phase 2

**Plan:** .grimoire/plans/20261221-02-privacy-firewall-phase2.md
**Branch:** feat/privacy-firewall-phase2 (from feat/privacy-firewall-phase1)
**Next:** Phase 3 plan (secret catalog, key-shape heuristic, custom rules).

### Log
- 2026-12-21: Plan approved, all tasks native.
- 2026-12-21: T1 native (single agent, no reviewer, small task); make test-rust passed (348). Redact acts like log_only until T3. Frontend privacy-pure.ts rejects "redact" until T7.
- 2026-12-21: T2 native APPROVED; main asked one fix round (tool args byte-identical when no valid span; overlap tie-break = earliest start, then lowest Category, doc matches). make test-rust passed (369). known.rs SecretString now pub(super) + Clone/Eq/Hash.
- 2026-12-21: T3 native APPROVED on first review; make test-rust passed per coder, privacy lib tests 78 passed after main renamed the phase 1 panic test (a scan panic is now a guard failure, HTTP 500 privacy_internal_error, not 502). Streaming map carried but unused until T6. Clippy --all-targets has errors in untouched test files (pre-existing).
- 2026-12-21: T4 native APPROVED; main asked one fix round for a restore_invalid test (cfg(test) hook). make test-rust passed (398). Main made one vacuous assertion strict. Header adds `;restore_invalid=N` only when N>0.
- 2026-12-21: T5 native APPROVED; main asked one fix round (escaped `\u003c` placeholders in JSON text, stream and non-stream; separate buffers per content/reasoning/tool call, tested interleaved). make test-rust passed (447). Known limit: a backslash run longer than the 40-byte hold window releases the placeholder unrestored (no leak). T6 must record unparsed_frames().
- 2026-12-21: T6 native APPROVED; main asked one fix round (no planted value in assertion output; 1/3/7-byte TCP chunk test, OpenAI only). make test-rust passed. Stream restore stats go to request details only; the header keeps redacted=N because stream headers are sent first.
- Follow-up (pre-existing bug, not fixed): stream translators OpenAI->Claude and OpenAI->Responses drop tool calls, so the 3x3 matrix checks tool args only for OpenAI clients or same-format providers.
- 2026-12-21: T7 native APPROVED after one docs fix round. Final checks: make test-rust exit 0 (0 failed), test:unit 95, check 0 errors, build ok, privacy Playwright 5 passed.
- 2026-12-21: User asked to close all open items; added T8, T9. T8 native APPROVED after 2 main-requested fix rounds (interleaved tool deltas buffered, full Responses message events, no silent drops; late tool name logged). make test-rust passed (466). Known: the late-name warn log carries the upstream message id in its request_id field, not the gateway request id.
- 2026-12-21: T9 native APPROVED on first review (SSE comment `: x-routrix-privacy ...` before the final frame; odd trailing backslash held with the next chunk). Final checks: make test-rust exit 0 (0 failed), test:unit 95, privacy Playwright 5 passed. Known: response.failed / response.incomplete streams get no comment (closed by T10).
- 2026-12-21: User asked why the small items were skipped; added T10. T10 native APPROVED on first review: tool blocks open once the name is known (arguments buffered), translator warns carry the gateway request id, privacy comment also before response.failed/incomplete. make test-rust exit 0 (0 failed).
- 2026-12-21: Bug found by user test: Recommended preset (mode log_only + redact categories) never redacted, because log_only mode ran only the shadow check. Fixed: each finding follows its category action in any mode except off; shadow runs only when nothing is redacted and some finding is log_only. 3 new api tests; make test-rust 482 passed; test:unit 95, check 0 errors.
- Ruling: restore_client_json has no ClientFormat parameter - one walk covers 3 formats - cost if wrong: add it later (2026-12-21).

### Decisions

## Done: Privacy firewall phase 1

**Started:** 2026-12-21 10:45 +07:00
**Goal:** Detect secrets and personal data per request with `log_only` and `block`, no values stored.
**Plan:** `.grimoire/plans/20261221-01-privacy-firewall-phase1.md`
**Next:** Phase 2 plan (reversible redaction); decide placeholder format first.

### Log

- 2026-12-21: T1 agy AGY_FAILED (2x KILLED_IDLE on make test-rust); user chose native to continue from agy's partial edits. Native APPROVED on first review; cargo fmt check and both cargo test runs passed (302 tests, 0 failed).
- 2026-12-21: T2 native APPROVED on first review; privacy tests 14 passed, 1 MB bench under 50 ms, cargo deny ok, make test-rust passed (315 tests).
- 2026-12-21: T3 native APPROVED on first review; privacy::known 7 passed, cargo deny ok, make test-rust passed (322 tests). Accepted limit: Aho-Corasick pattern bytes and decrypted connection values are not zeroized.
- 2026-12-21: T4 native APPROVED on first review; make test-rust passed. `privacy_policy()` is async (DB load on cache miss, generation counter guards stale loads). Main checked settings writers: PATCH and import route invalidate; legacy JSON import runs only at startup (main.rs:600) before the cache is used.
- 2026-12-21: T5 native APPROVED on first review; make test-rust passed (335 tests). Main fixed a T4 bug found while checking T5: `from_value` filled every category with log_only, so `{"mode":"block"}` blocked nothing; it now starts empty so missing categories follow `mode`. Two T5 tests updated to list every category; make test-rust passed again (335). Open notes: inline scan path has no panic guard (only spawn_blocking maps panic to 502); no Local Chat test.
- 2026-12-21: T6 native APPROVED on first review; make test-rust passed (337 tests). `mask_text(text, &KnownCredentials)` uses the shared detectors. Open notes: cut-boundary test is weak, no multibyte-boundary test, and 8 KiB+ of redaction-heavy text could shrink below 4096 and expose a partial value at the read tail (judged very unlikely).
- 2026-12-21: T7 native APPROVED on first review; make test-rust passed (340 tests). Missing tool call id falls back to `call_{i}`.
- 2026-12-21: T8 agy APPROVED on first review (1 run, 154k tokens); test:unit 92 pass, check 0 errors, build pass. 390 px checked by CSS only. Mode badge colors look off (ok for block, redacted for log_only).
- 2026-12-21: Final checks: make test-rust passed, make test-unit passed (92).
- 2026-12-21: User asked to close all review notes; added T9 (native) and T10 (agy). T9 APPROVED after one main-requested fix round for read_cut coverage; make test-rust passed (346). A cut preview now drops its last token even when harmless.
- 2026-12-21: T10 agy DENIED (agy's own permission check refused `npx playwright test`, 111k tokens); user chose native. Native kept agy's edits unchanged; APPROVED on first review. test:unit 92, check 0 errors, build pass, Playwright spec 4 passed (390 and 1440 px, no overflow).

### Decisions

- Ruling: `aho-corasick` moves from T2 to T3 - T2 has no user of it and an unused dependency adds noise - cost if wrong: none, T3 adds it (2026-12-21).
- Ruling: missing categories in a stored policy follow `mode` (spec wording) - the UI always sends the full map, so only API users see the difference - cost if wrong: one-line revert (2026-12-21).
- User moved T2-T7 to native after T1 AGY_FAILED; agy stays for T8 (2026-12-21).


## Done: Dashboard Overview V2

**Started:** 2026-12-19 15:51 +07:00
**Goal:** Menetapkan aturan UI/urutan baca untuk Overview V2 lalu mengimplementasikan dashboard tanpa data simulasi produksi.
**Plan:** `.grimoire/plans/20261219-01-dashboard-overview.md`
**Next:** Handoff T5 verification; changes remain unstaged and uncommitted.

### Spec

- Handoff T2–T5 wajib memuat cuplikan hasil `check`/`build`/`test` yang aman, hash/subject `git log` hanya commit task, pengukuran `scrollWidth` vs `clientWidth` pada viewport 390 dan 1440, serta membedakan web app aktual dari mockup.
- Jangan restart atau menduplikasi pekerjaan; jangan ubah Serve, SSH, source backend/API contract di luar scope plan, atau menyalin data simulasi mockup ke produksi.
- T2 menunggu T1; T3 menunggu T2; T4 menunggu T3; T5 menunggu T4. Unknown/error harus tetap unknown, bukan nol atau onboarding palsu; status health/SSE harus jujur dan data sensitif tidak dirender.

### Decisions

- T1 approved lalu in-progress pada branch `feat/dashboard-overview`, baseline `898408147deeb7d67c5efa179cc8a58499668fac`; T1 memakai `DESIGN.md`, token `--rx-*`, shell existing, dan mockup V2 hanya sebagai referensi visual (2026-12-19).
- T1 mempertahankan hierarki Gateway → alerts terverifikasi → Quick Stats → Provider/Usage → Live Activity → Resources; tidak menambah style global atau menyalin angka simulasi/quota/host metrics dari mockup (2026-12-19).
- T2 ruling: tanpa resolver deployment otoritatif, tampilkan `/v1` sebagai API path, bukan URL; copy dan pilihan manual tersedia, base URL ditandai unknown. Reversibel jika resolver tersedia (2026-12-19).
- T2 ruling: checklist menggambarkan konfigurasi saat ini, hanya bila fetch provider dan key berhasil dan setidaknya satu kosong; Local Chat adalah CTA uji, bukan status selesai. Ini menghindari klaim fresh install tanpa sinyal otoritatif (2026-12-19).

### Log

- 2026-12-19 15:51: Read plan, DESIGN.md, UI/code-rules, existing dashboard token/component sources, and offline V2 reference assets; recorded T1 decisions and handoff evidence requirements.
- 2026-12-19 15:51: T1 design verification: mockup V2 compared against `DESIGN.md`; existing shell/tokens and mobile stacking selected; no source UI edits.
- 2026-12-19 16:20: T2 implemented: health is API reachability, resource/API failures remain `—`, relative `/v1` is explicitly an API path with clipboard/manual fallback, Local Chat is the test-request CTA, and checklist appears only for successful incomplete provider/key configuration. `npm run test:unit` passed 83 tests; `npm run check` passed with 0 errors/warnings; `npm run build` passed. Sanitized browser fixture verified healthy/failed health, fresh/partial configuration, failed provider/pool fetches, clipboard fallback, correct links, and app overflow at 390/1440 (`scrollWidth === clientWidth`).
- 2026-12-19: T3 implemented against existing usage stats/breakdown clients: today quick stats, explicit 7-day daily request bars, model request breakdown, Usage link, independent partial-failure states, empty usage messaging, estimated-cost unknown handling, and truncated-ranking guard. Tests-first evidence: initial unit run failed because new helpers were absent; after implementation `npm run test:unit` passed 84 tests, `npm run check` passed with 0 errors/0 warnings, and `npm run build` passed. No backend/schema/dependency/Serve changes.
- 2026-12-19: T3 sanitized browser harness verified the actual `/dashboard` web app with identical mocked API fixtures: requests `12`, tokens `150`, estimated cost `$0.2500`; 7d daily requests `5, 15`; model request order `model-b=15`, `model-a=5`; requests were confirmed as `/api/usage/stats?period=today`, `/api/usage/stats?period=7d`, and `/api/usage/breakdown?period=7d&limit=50`. Browser measurements: viewport 390 `scrollWidth=390/clientWidth=390`; viewport 1440 `scrollWidth=1440/clientWidth=1440`. Partial today/week/breakdown failures left unaffected blocks readable; empty usage displayed no-usage messages; zero cost with requests displayed `—`; truncated breakdown withheld ranking while daily usage remained visible. Touched-file identifier scan found no unused names.

- 2026-12-19: T4 partial implementation: provider enabled/total, provider-without-enabled alerts, snapshot activity and stream state. Tests-first unit run failed on missing helper module; subsequent unit run passed 85 tests and `npm run check` reported 0 errors/warnings. Pool `testStatus` is editable by users, so it is not proof of a last-test failure; pool alerts are omitted. T4 remains incomplete: stream lifecycle and UI edge cases lack tests/browser verification; do not mark approved.

- 2026-12-19: Dedicated T4 completion: reused EventSource lifecycle; active count is unknown until a valid snapshot and after disconnect; snapshots replace the feed, limited to five; subscription closes on navigation. Controlled actual-app browser fixtures verified reconnection, replacement without duplicate entries, cleanup, enabled/disabled/unknown provider alerts, T3 today and 7d data, partial/truncated usage, and viewport 390/390 and 1440/1440 scrollWidth/clientWidth. Pool alerts remain omitted: editable `testStatus` does not verify a last-test failure. No real provider was used; independent review and T5 remain.

- 2026-12-19: T4 independent review returned NEEDS_CHANGES: malformed stream snapshots could be normalized into fabricated success values. Fix round 1 adds whole-snapshot field validation against server-emitted active/recent/top-level shapes and avoids normalization coercion. Tests-first controlled browser run failed on malformed recent status before wiring validation; unit and browser validation cover malformed entries, absent fields, nullable server fields, and recovery. Independent re-review remains pending.

- 2026-12-19: T5 verification of actual `/dashboard` with sanitized intercepted API fixtures and controlled EventSource, not mockup or live provider: 390 and 1440 widths measured 390/390 and 1440/1440 including long names; keyboard Tab reached visible focus, provider and Usage links had correct paths, loading and empty usage shown, failed provider fetch did not trigger onboarding. Existing fixture asserts today 12 requests/150 tokens/$0.2500, daily 5/15, model ranking 15/5, partial/truncated failures, and stream reconnect/replacement/cleanup. `npm run check` 0 errors/warnings; `npm run build` passed; `npm run test:unit` 86 passed; overview Playwright 7 passed; `git diff --check` passed before tracking update. No live provider, real SSE backend, or production browser integration tested. T4 independent review approval supplied by handoff.

## Done: Percepat CI Routrix — Phase 1 dan 2

**Completed:** 2026-12-18 21:45 +07:00 | **Started:** 2026-12-18 21:05 +07:00 | **Branch:** `ci/optimize-build-cache` | **Plan:** `.grimoire/plans/20261218-05-ci-cache.md`
**Summary:** Recorded empirical GHA baseline & contract across PR (`n=6`, median wall `255.0s`, runner `626.5s`), `push` `development` (`n=3`), `release` (`n=1`), and cold runs in `.grimoire/evidence/ci-cache.md` (T1); pinned `taiki-e/install-action` (`v2.91.3` SHA `501bf35...`, `cargo-deny@0.22.3`, removed unused `rust-cache` in `supply-chain`) and enabled `npm ci --prefer-offline --no-audit` in `frontend`/`e2e` (T2); split `Dockerfile` Stage 2 with `cargo-chef` `v0.1.78` (`TARGETARCH`-verified SHA256, `/src/target` retained in image layer for `type=gha,mode=max`) (T4); evaluated Playwright Chromium cache (T3) and `e2e` Rust cache / `sccache` (T5) and retained baseline per the unmeasured-optional rule. All local Rust (`336` default + `337` `e2e-fixture`), `cargo deny check`, frontend (`check`, `78/78` unit, `build`, `npm audit`), and `make test-e2e` (`2/2` + `8/8` + `1/1`) checks passed. Unrun/unmeasured: `actionlint` (not installed), Docker `buildx`/`docker-smoke.sh` (OrbStack stopped; `docker-smoke.sh` CI-only), and 3x post-change GHA Linux runs (branch not pushed by agent).
Rulings: executed T2 and T4 via parallel subagents (`ci-implementer`) with disjoint files and sequential coordinator commits (`d9365ea`, `0ae47f3`, `a74ffa2`, `57e0683`, T5) per user request (2026-12-18).

## Done: Preserve tool `strict` flag across Chat and Responses translation

**Completed:** 2026-12-18 19:22 +07:00 | **Started:** 2026-12-18 19:10 +07:00 | **Branch:** `subagent` | **Plan:** `.grimoire/plans/20261218-04-preserve-tool-strict.md`
**Summary:** Merged latest `origin/development` (`f3556cf`), preserved `strict: Option<bool>` through `parse_tools` -> `NormalizedTool` -> Chat/Responses rendering (omitted when absent or targeting Claude; non-booleans ignored), updated `tool_schema_debug` normalized summary, and verified full Rust suites (336 default + 337 `e2e-fixture` tests passed, 0 clippy issues on touched files).
Rulings: committed Stage 2-3 opt-in tracing/tests separately (`2e2aed6`) so T1 stays surgical; left historical `done` plans in `.grimoire/plans/` untouched to avoid out-of-scope bulk deletion.

## Done: 9router-Parity Pricing Engine, `models.dev` Catalog Sync & Settings Controls

**Completed:** 2026-12-18 15:40 +07:00 | **Started:** 2026-12-18 15:28 +07:00 | **Branch:** `feat/pricing-catalog-sync`
**Plan:** `.grimoire/plans/20261218-03-pricing-catalog-sync.md`
**Summary:** Implemented 9router-parity 6-step pricing resolution + `cached_tokens` math (T1), slim `models.dev` catalog parser/cache in SQLite `kv` with export exclusion and idempotent zero-cost backfill (T2), authenticated/CSRF `GET/POST /api/pricing/sync` + settings validation + low-overhead background scheduler (T3), Settings page `PricingSyncCard.svelte` controls + unit tests (T4), and `docs/pricing-sync.md` with Mermaid `flowchart TD` diagram + cross-links (T5). All 328 Rust tests, frontend unit tests, `svelte-check`, and `vite build` passed.

## Done: Provider /models import endpoint & model test spinner

**Completed:** 2026-12-18 14:49 +07:00 | **Started:** 2026-12-18
**Summary:** Implemented `GET /api/providers/{id}/models` (SSRF-guarded, Claude/OpenAI auth, node URL fallback), promoted it to `NativeVerified` in the compatibility corpus, and added a `LoaderCircle` loading spinner on the per-model test button.

All 3 tasks committed on `feat/provider-models-import-and-test-spinner` via Hydrogen subagents (`012a0ed`, `53d0851`, T3).

## Done: Default password, forced change, reset

**Started:** 2026-12-15 WIB
**Goal:** Default `routrix-password` with forced change, Settings change form, terminal reset.
**Plan:** `.grimoire/plans/20261215-01-default-password-change.md`
**Result:** T1-T5 committed on `feat/default-password-change`; `make test` passed (2026-12-15). Open: some gateway/timeout tests can hang (not touched by this branch).

## Done: Admin per-API-key limits

**Started:** 2026-12-13 WIB
**Goal:** Independent token quotas, RPM and concurrency with swappable limiter and admin modal.
**Plan:** `.grimoire/plans/20261213-01-api-key-limits.md`

### Steps

- [x] T1: Durable policy and admin API (acceptance tests and independent review approved)
- [x] T2: Backend-independent admission and in-memory implementation (independent review approved)
- [x] T3: Gateway admission and streaming permit lifecycle (request supervisor & pre-header cleanup verified; all admission & streaming tests pass)
- [x] T4: Durable soft token quota checks (schema v4 `apiKeyUsage`, UTC quota enforcement, persistence failure surfacing, and quota/rollover/overshoot tests pass)
- [x] T5: Admin limits modal and clear usage summary (`GET /api/keys` committed usage summary, `ApiKeyLimitsModal`, `limits-pure`, unit tests, `svelte-check`, and `vite build` pass; Playwright E2E spec added)
- [x] T6: Integration verification, documentation and review (docs, full Rust + frontend + all 3 Playwright E2E suites, and independent review `5fa110f9-ddc2-4df2-adca-8930756b1318` APPROVED)

### Decisions

- User approved full implementation with an abstract limiter, initial in-memory backend, UTC and soft token cap; no new dependency, merge or push. A WIP checkpoint commit (`f07ec51900440b42754b2876c07e9ff8dec53de8`) was completed earlier; no additional commit, staging, merge, or push performed.
- Quota enforcement in `apps/server/src/features/keys/quota.rs` runs prior to `admission::admit` using admission-time UTC epoch (`ctx.date_key` / `ctx.now_secs`), omitting `Retry-After` on lifetime caps and failing closed (`503`) on DB read/write accounting errors without exposing upstream secrets.
- `GET /api/keys` and `GET /api/keys/{id}` include committed `usage: { dailyTokens, monthlyTokens, lifetimeTokens }` via `read_all_api_key_usages` / `read_api_key_usage`, while `PUT /api/keys/{id}` from `ApiKeyLimitsModal` sends only the 5 limit fields so concurrent edits to name/active/access are never clobbered.
- Fixed pre-existing `DashboardShell.svelte` ARIA landmark (`aria-label="Dashboard navigation"` moved from `<aside>` to `<nav>`) so `dashboard-management.spec.ts:400` passes cleanly.

### Blockers

- None (T1–T6 completed and verified; uncommitted working tree preserved per user instruction).

### Log

- 2026-12-14: Moved `aria-label="Dashboard navigation"` onto `<nav class="rx-nav">` in `frontend/web/src/features/dashboard/components/DashboardShell.svelte` and verified all frontend suites: `npm --prefix frontend/web run test:unit` (26/26), `check` (0 errors/0 warnings), `build` (11 routes), `test:e2e` (2/2), `test:e2e:production-auth` (7/7), and `test:e2e:dashboard` (1/1).
- 2026-12-14: Ran Playwright E2E suites on port `20127` (`BypassSandbox: true`): `test:e2e` (2/2 passed), `test:e2e:production-auth` (7/7 passed), `test:e2e:dashboard` failed at pre-existing `dashboard-management.spec.ts:400` (`DashboardShell.svelte:57` `<aside>` vs `<nav>` landmark mismatch from `6d01b5f`).

- 2026-12-14: Completed T4 quota enforcement (`apps/server/src/features/keys/quota.rs`, `apps/server/src/features/usage/key_usage.rs`, `apps/server/src/shared/http/clock.rs`, `executor.rs`, `executor_io.rs`, `streaming.rs`, `api_tests/gateway_quota_tests.rs`), T5 admin limits UI (`apps/server/src/features/keys/{repo,handlers}.rs`, `frontend/web/src/lib/api-client.ts`, `frontend/web/src/features/keys/{services/keys-api.ts,logic/limits-pure.ts,logic/keys.ts,ui/ApiKeyLimitsModal.svelte,ui/ApiKeyLimitsModal.css,ui/ApiKeyRow.svelte,ui/KeysPage.svelte,ui/KeysPage.css}`, `tests/feature-logic.test.ts`, `tests/dashboard-management.spec.ts`), and T6 documentation (`README.md`).
- 2026-12-14: Verified after final code edits: `cargo fmt --check`, `cargo check --workspace --tests --offline --locked`, `cargo check --workspace --tests --features server/e2e-fixture --offline --locked`, `cargo test --workspace --offline --locked` (162 lib + 4 main + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 173 passed; `BypassSandbox: true`), `cargo test --workspace --features server/e2e-fixture --offline --locked` (162 lib + 6 main + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 175 passed; `BypassSandbox: true`), `npm --prefix frontend/web run test:unit` (26/26 passed in 10 suites), `npm --prefix frontend/web run check` (`svelte-check`: 0 errors, 0 warnings), `npm --prefix frontend/web run build` (11 prerendered routes). Independent review (`5fa110f9-ddc2-4df2-adca-8930756b1318`) returned **APPROVED**. Not run (blocked by `PID 23538` on port 20127): `test:e2e`, `test:e2e:production-auth`, `test:e2e:dashboard`.

---

Latest plan: .grimoire/plans/20261214-01-usage-live-graph-parity.md (done)

## Done: Usage Live Graph, `cachedTokens` Migration, & 9router-Style Layout

**Started:** 2026-12-14 | **Baseline:** `development` commit `b0f3fa3` (branch `feat/usage-live-graph`)
**Goal:** Add SQLite schema v3 `cachedTokens` tracking, authenticated `/api/usage/stream` SSE in-flight telemetry, and 9router-style Usage overview layout with a lightweight 60fps SVG `ProviderTopology` and `RecentRequestsFeed`.
**Completed:** 2026-12-14 | Changes remain unstaged/uncommitted on `feat/usage-live-graph` (post-review enhancements verified via Rust/frontend test suites).
**Plan:** `.grimoire/plans/20261214-01-usage-live-graph-parity.md`
**Summary:**
- Bumped `SCHEMA_VERSION` 2 → 3 with idempotent `ALTER TABLE usageHistory ADD COLUMN cachedTokens INTEGER NOT NULL DEFAULT 0` (pre-migration backup `pre-schema-v2.sqlite` preserved), v2 export import compatibility, and OpenAI/Responses/Claude cached-token extraction across streaming and non-streaming gateway paths.
- Fixed combo/alias model attribution so gateway streaming/non-streaming records persist `candidate.upstream_model` (e.g. `wz/deepseek-v4.1-flash`, `cx/gpt-...`) in `usageHistory.model`, `requestDetails.model`, and `UsageLiveTracker`, while preserving the triggering combo/alias in `usageHistory.meta` (`requestedModel`) and `requestDetails.data.request`.
- Extended `/api/usage/breakdown` (`UsageBreakdown`, `UsageBreakdownItem`) with `lastUsed` and grouped `modelDetails` (`(model, providerId, providerLabel, requestedModel)`), plus `requestedModel` on `/api/usage/history` and `/api/usage/stream`.
- Added RAII `ActiveRequestGuard` + `UsageLiveTracker` broadcast state on `ProductionState` and authenticated `GET /api/usage/stream` SSE (`401` fail-closed, keepalive ping, sanitized metadata only).
- Rebuilt `UsagePage.svelte` with Routrix `--rx-accent` (`#78d4ff`) `Overview | Details` tabs (with icon & details count badge), period pills (`Today`–`All`), 5 KPI cards, custom lightweight SVG `ProviderTopology.svelte` (zero `<feTurbulence>` filters, zero idle timers, pan/zoom/fit), isolated 1s `RecentRequestsFeed.svelte`, smooth SVG AreaChart `DailyUsageChart.svelte` (`Tokens | Requests | Cost` with hover tooltip), 9router-layout `UsageBreakdown.svelte` (distinct `--rx-accent`-aligned `By Provider` & `Top Models` palettes + compact top-aligned `Top Models` spacing, full-width `Usage by Model / Provider / Account / API Key` table with `Costs | Tokens` toggle, `Last Used`, allocated cost breakdown, expandable `▸`/`▾` grouped model rows without desktop horizontal overflow at `1280px`), `via <requestedModel>` attribution badges across feeds/history/details, and removed `PricingRatesCard` from Usage UI (keeping backend `/api/pricing` intact).
- Added sanitized upstream error body preview (max 4 KB, JSON/inline `Bearer`/`sk-...` secret redaction, zero body storage on `200 OK`) in `gateway/executor_io.rs` + `executor.rs`, plus `RequestDetailModal.svelte` (wrapped `.modal-detail-json` without horizontal scroll, subtle vertical scrollbar, Copy JSON) and `UtcCalendarModal.svelte` split cleanly out of `RequestDetailsPanel.svelte` (5-column filter bar, header `Reset filters` + icon-only Refresh, aligned 1-line table cells, and zero desktop overflow at `1280px` on both `RequestDetailsPanel` and `UsageHistoryTable`).
- Added shared `$lib/datetime.ts` (`formatUserDateTime` with device locale + timezone such as `Senin, 14 Des 2026, 16:46:12 WIB`, `formatUserDate`, `formatUserTimeZoneLabel`) wired across `UsageHistoryTable`, `RequestDetailsPanel`, `RequestDetailModal`, `RecentRequestsFeed`, `UsageBreakdown`, and `keys-pure.ts` (`formatKeyCreatedDate`).
- Revamped `RequestDetailModal.svelte` (+ `detail-blocks.ts`) with a 2x2 summary grid, upstream sanitized error body callout, and 4 default-collapsed accordion blocks (`Provider`, `Request`, `Response`, `Raw JSON`); left-aligned full-width `DailyUsageChart` SVG (`1040x175`, `xMinYMid meet`, `height: auto`); and aligned `RecentRequestsFeed` columns (`table-layout: fixed`, 2-column `In / Out` grid).
- **Limitation:** Live smoke / full dashboard E2E (`run-live-usage-smoke.mjs` / `run-dashboard-e2e.mjs`) stopped at `port preflight: port unavailable` because canonical port `20127` was occupied by an external process (left untouched); all Rust tests (`cargo test --workspace --offline --locked` and `--features server/e2e-fixture`, including sanitized 401 error body tests), `svelte-check`, Vite build, 41 frontend unit tests, and 29 Usage Playwright fixture tests passed.

### Steps

- [x] T1: Schema v3 `cachedTokens` migration, gateway extraction, & v2 import compat
- [x] T2: RAII in-flight tracker & authenticated `/api/usage/stream` SSE
- [x] T3: Frontend 9router-style Usage UI, SVG `ProviderTopology`, & `RecentRequestsFeed`
- [x] T4: Backend/frontend checks, 29 Usage Playwright fixture tests, & independent review (APPROVED)
- [x] T5: Smooth AreaChart, 9router Breakdown layout parity, expandable combo/model attribution (`upstream_model` + `via <requestedModel>`), & full verification
- [x] T6: Breakdown palette/spacing polish, sanitized provider 4xx error body capture, `Inspect JSON` & UTC Calendar modals, Usage Pricing UI removal
- [x] T7: Split detail/calendar modals, tighten chart/table spacing & wrapping without desktop overflow, icon-only Refresh, shared user-timezone datetime helper (`$lib/datetime.ts`)
- [x] T8: Full-width left-aligned `DailyUsageChart` SVG, locale+timezone `formatUserDateTime`, accordion `RequestDetailModal` (default collapsed `Provider`/`Request`/`Response`/`Raw JSON`), aligned `RecentRequestsFeed`, & full verification (41 unit + 29 Playwright + Rust suites)

## Done: Live authenticated usage smoke

**Started:** 2026-12-13 | **Baseline:** Phase4 commit `40222e646d9911029cd034465abc95350868f018`
**Goal:** Exercise the real dashboard and production-auth backend against isolated synthetic SQLite data with no provider traffic.
**Completed:** 2026-12-14 | Independent review APPROVED. Smoke changes remain unstaged/uncommitted on baseline `40222e646d9911029cd034465abc95350868f018`.
**Plan:** `.grimoire/plans/20261213-03-live-usage-smoke.md`
**Summary:** Verified real authenticated dashboard → production-auth Rust backend integration against isolated synthetic SQLite data (`Live usage smoke completed; owned resources cleaned.`, zero external requests, zero temp roots remaining, port 20127 free). No API, schema, migration, or dependency changes. Non-blocking note: `frontend/web/playwright.config.ts` does not ignore `live-usage-smoke.spec.ts`, so default `npm run test:e2e` requires either skipping it or running `run-live-usage-smoke.mjs` directly.

### Steps

- [x] Prepare approved smoke plan and factual Phase4 tracking correction
- [x] Implement and run isolated live smoke harness
- [x] Independent review after implementation and coordinator checks (APPROVED)

### Decisions

- Temporary synthetic auth configuration is approved only under the task-owned private temp root; runtime values must never be printed, shell-read, logged, or committed.
- Smoke changes remain unstaged and uncommitted.

### Log

- 2026-12-13: Verified clean baseline on `feat/usage-phase1-parity` at `40222e646d9911029cd034465abc95350868f018`.
- 2026-12-13: Previous smoke failure was hidden by generic diagnostics; its precise failing stage and root cause were not established. Source inspection found inherited child environments and forwarded test output, preventing safe diagnosis; cleanup verification also needed strengthening. Added isolated child environments, redacted stage diagnostics and exact-root/owned-child cleanup checks. Current preflight reports canonical port 20127 unavailable; the unknown owner was not inspected or signaled. Node syntax checks passed and launcher fault injection passed 6/6. A focused launcher attempt stopped at port preflight with exit 1; production auth and SQLite were not exercised. Offline Cargo with a fresh isolated Cargo/Rustup home remained unverified and may require a task-owned toolchain/dependency cache. An attempted fault check under an empty environment also failed before harness execution because the approved temp parent was absent; no repository runtime was involved.
- 2026-12-13: Applied one harness-only diagnostic fix: Cargo build now runs from the repository workspace root with `--workspace --release --offline --locked` and isolated `CARGO_HOME`, `RUSTUP_HOME`, `CARGO_TARGET_DIR`, and minimal environment; stderr remains suppressed except for a redacted first-line category. Node syntax checks passed. The single isolated build attempt failed at `cargo build` with exit 1, category `toolchain-unavailable`; no smoke retry ran, and production auth/SQLite/dashboard were not exercised. Harness cleanup completed without a reported cleanup error.
- 2026-12-14: Safe metadata showed installed Rust 1.92.0 toolchain and local Cargo registry cache; launcher syntax and fault checks passed 6/6. Added task-owned cache/toolchain preparation without reading user config or credentials. Added allowlisted test phase markers and response-header-timeout category capture without forwarding raw output. Final live attempt on preflight-free port 20127 failed before server startup at `cargo build`: sanitized exit 101, first-line category `unclassified`; therefore the prior `Timed out waiting for response headers` phase remains unconfirmed and no dashboard assertion evidence exists. Cleanup verification passed: owned temporary roots=0 and canonical port 20127 free. No product/backend changes made.
- 2026-12-14: Sanitized Cargo diagnosis established the root cause: `rustc 1.92.0` fails MSRV for `sqlx@0.9.1` (`sqlx-core@0.9.1`, `sqlx-sqlite@0.9.1`, requires `rustc 1.94.0`). Updated harness only: `run-live-usage-smoke.mjs` uses installed `1.99.1-aarch64-apple-darwin`, sets `enableControl: false` (socket path under `tempParent` reached 109 bytes > macOS 104-byte `sun_path` limit; `control.sock` unused by smoke test), and raises cold release build timeout (`commandTimeoutMs: 600_000`, total `720_000`); `production-auth-launcher.mjs` classifies `rustc .* is not supported` as `toolchain-unavailable` and supports `enableControl !== false`; `live-usage-smoke.spec.ts` adds `declare const process` for `svelte-check`. Coordinator checks passed after final edits: `npm --prefix frontend/web run check` (0 errors, 0 warnings), `npm --prefix frontend/web run build`, `npm --prefix frontend/web run test:unit` (32/32), `real-process-lifecycle-tests.mjs` (6/6), and live smoke `node frontend/web/scripts/run-live-usage-smoke.mjs` (`exit 0`, `Live usage smoke completed; owned resources cleaned.`, zero external requests, zero temp roots left, port 20127 free). All smoke changes remain unstaged/uncommitted on baseline `40222e6`.

## Done: Usage Phase 4 — Request Details Filters and Pagination

**Started:** 2026-12-13 | **Baseline:** Phase3 commit `c20fa38`
**Goal:** Add authenticated metadata-only request-details filters and pagination while preserving defaults and recursive sanitization; add independent responsive UI controls.
**Completed:** 2026-12-13 | T1/T2/T3 independently reviewed APPROVED. Committed as `40222e646d9911029cd034465abc95350868f018`.
**Summary:** Added authenticated request-details filtering/pagination with strict UTC date bounds, complete safe provider/model options enumeration, independent accessible responsive controls, stale-response protection, and deterministic backend/frontend coverage. No migration/dependency/body storage or secret exposure added. Manual visual, keyboard, touch, and screen-reader review remain unrun; live authenticated integration and large-history performance remain untested.

### Steps

- [x] T1: Backend request-details filters and pagination (review APPROVED)
- [x] T2: Authenticated provider/model enumeration endpoint (user-approved expansion; review APPROVED)
- [x] T3: Frontend request-details controls, complete options, and state (review APPROVED)

### Decisions

- Details filters use only stored `provider`, `model`, `status`, `timestamp` metadata; no prompt/response body filtering or storage.
- Details remain independent of the summary period selector; explicit date filters control details.
- Phase4 changes were committed as `40222e646d9911029cd034465abc95350868f018`; subsequent live-smoke changes remain unstaged and uncommitted.


## Done: Usage Phase 3 — Top-N Breakdown

**Completed:** 2026-12-13 | **Started:** 2026-12-13 08:02 WIB
**Summary:** Implemented authenticated top-N usage breakdown and responsive Usage UI; T1/T2 independently APPROVED, Rust default/fixture tests and frontend unit/fixture tests passed. Workspace clippy with denied warnings remains unsuccessful on pre-existing unrelated lint diagnostics; live backend and large-history performance not tested.

## Done: Usage Phase 2

**Completed:** 2026-12-13 06:56 WIB | **Started:** 2026-12-12 22:59 WIB
**Goal:** Consistent UTC period filtering and paginated usage history.
**Plan:** .grimoire/plans/20261212-01-usage-phase2.md

### Steps

- [x] T1: Backend periods and pagination (review APPROVED)
- [x] T2: Dashboard controls and state (review APPROVED)

### Decisions

- User approved option A and continuation on existing branch with Phase 1 changes preserved; no commit.
- User approved excluding future timestamps from limited periods, inclusive through captured state.clock now; all includes all records (2026-12-13).

### Blockers

- User approved rustfmt-only edits to exactly the three pre-existing formatter-drift files; no other formatting scope is allowed (2026-12-13).

### Log

- 2026-12-12 22:59 WIB: Recorded approved scope and baseline branch/HEAD; T1 delegated.
- 2026-12-13 05:33 WIB: User approved limited-period upper bound and resumed implementation.
- 2026-12-13 05:44 WIB: T1 implemented; formatter baseline drift identified.
- 2026-12-13: T1 independent review APPROVED after test fixes; Rust default 146 and fixture 148 tests passed.
- 2026-12-13: T2 tests/check/build passed; review requested race synchronization/overlap tests and mobile layout fix.
- 2026-12-13: T2 fixes verified; frontend review APPROVED with 30 unit and 13 fixture browser tests.
- 2026-12-13 06:56 WIB: Plan tasks completed; all changes remain unstaged per user instruction.

## Done: Usage Phase 1 frontend parity

**Completed:** 2026-12-12 22:16 WIB | **Started:** 2026-12-12
**Summary:** Added daily usage display and estimated history costs; unit tests passed (27), and Svelte check passed without diagnostics. Full verification and browser integration remain for coordinator.

Latest plan: .grimoire/plans/20261211-06-rust-feature-first-phase4.md (done; T1–T5 verified)

## Done: Rust Backend Feature-First Refactor — Phase 4

**Completed:** 2026-12-11 20:26 (WIB) | **Started:** 2026-12-11 (WIB)
**Summary:** Completed the Phase 4 feature-first Rust backend refactor under `apps/server/src/`: extracted `features/usage/{mod,pricing,repo,handlers}.rs`, `features/settings/{mod,repo,export_repo,import_repo,legacy_9router,handlers}.rs`, `features/auth/{password_body,handlers}.rs`, and `features/gateway/{mod,handlers,executor,executor_io,streaming,translate/{mod,request_parse,request_parse_helpers,request_render,response,response_from_openai,sse_from_upstream,sse_from_claude,sse_from_responses,sse_to_client,tests}}.rs`; split monolithic test modules into `db_tests/` (8 files), `api_tests/` (19 files), and `main_tests/` (3 files); replaced `db.rs` (15L), `translate.rs` (5L), `storage.rs` (6L), and slimmed `api.rs` (240L) and `main.rs` (165L) while preserving all `server::*` public module paths. Every `.rs` file in `apps/server/src/` (143 files, 24,203 lines total) is audited `<= 297` lines.
**Decisions:** Decomposed large runtime modules (`gateway/executor` -> `executor.rs` + `executor_io.rs`; `gateway/translate` split per parser/renderer/response/SSE direction) and oversized integration-style unit tests (`api_tests/*_checks.rs`, `db_tests/usage_sanitization_tests.rs`, `main_tests/*`) so every source and test module stays under 300 lines cleanly while preserving 100% of assertions and security gates.
**Evidence:** Commands run after final code edits: `cargo fmt --check`, `cargo check --workspace --tests --offline --locked` (0 warnings), `cargo check --workspace --tests --features server/e2e-fixture --offline --locked` (0 warnings), `cargo test --workspace --offline --locked` (128 lib + 4 main + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 139 passed; `BypassSandbox: true`), `cargo test --workspace --features server/e2e-fixture --offline --locked` (128 lib + 6 main + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 141 passed; `BypassSandbox: true`), line-count audit across all `.rs` files in `apps/server/src/` (max 297 lines) | Not run: frontend/E2E suites (zero API contract or frontend edits in Phase 4).

---

Latest plan: .grimoire/plans/20261211-05-rust-feature-first-phase3.md (done; T1–T4 verified)

## Done: Rust Backend Feature-First Refactor — Phase 3

**Completed:** 2026-12-11 16:54 (WIB) | **Started:** 2026-12-11 (WIB)
**Summary:** Extracted 4 vertical domain slices into `apps/server/src/features/` plus `shared/http/guards.rs` (186 lines): `features/providers/{mod.rs,repo.rs,node_repo.rs,legacy_9router.rs,handlers.rs,node_handlers.rs,validate_handlers.rs}`, `features/proxy_pools/{mod.rs,repo.rs,helpers.rs,handlers.rs,probe_handlers.rs}`, `features/keys/{mod.rs,repo.rs,handlers.rs}`, and `features/models/{mod.rs,repo.rs,candidate_repo.rs,handlers.rs,combo_handlers.rs}`, updating `shared/db_core/legacy_import.rs` to call feature importers directly while keeping `server::db::*` and `server::api::*` public contracts intact. Every Phase 3 file is <= 281 lines; `db.rs` shrank from 4,167 -> 2,698 lines and `api.rs` from 7,078 -> 5,546 lines.
**Decisions:** Split validation/probe/candidate/combo sub-modules cleanly so no handler or repository file exceeds ~300 lines; keep all remaining domain extraction (`usage`, `settings`, `auth` HTTP routes, `gateway` + `translate/`, and unit test module splitting) scoped cleanly for Phase 4.
**Evidence:** Commands run after final edits: `cargo fmt --check`, `cargo check --workspace --tests --offline --locked`, `cargo check --workspace --tests --features server/e2e-fixture --offline --locked`, `cargo test --workspace --offline --locked` (128 lib + 4 main + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 139 passed; `BypassSandbox: true`), `cargo test --workspace --features server/e2e-fixture --offline --locked` (128 lib + 6 main + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 141 passed; `BypassSandbox: true`) | Not run: frontend/E2E suites (zero API contract or frontend edits in Phase 3).

---

Latest plan: .grimoire/plans/20261211-04-rust-feature-first-phase2.md (done; T1–T4 verified)

## Done: Rust Backend Feature-First Refactor — Phase 2

**Completed:** 2026-12-11 16:26 (WIB) | **Started:** 2026-12-11 (WIB)
**Summary:** Extracted shared backend infrastructure into feature-first `apps/server/src/shared/` slices with backward-compatible facades: `shared/outbound/{mod.rs,types.rs,dns.rs,proxy.rs,stream_pump.rs,http_client.rs,request_builder.rs,tests/{mod.rs,pinning_redirect_tests.rs,stream_proxy_tests.rs}}` + `outbound.rs` (9 lines), `shared/stream/{mod.rs,aggregate.rs,tests.rs}` + `stream.rs` (1 line), `shared/db_core/{mod.rs,helpers.rs,models.rs,routing_models.rs,usage_models.rs,sanitize.rs,migrations.rs,legacy_import.rs,legacy_backup.rs}` (trimmed 1,131 lines from `db.rs`), and `shared/http/{mod.rs,clock.rs,state.rs,extractors.rs,reauth.rs,legacy_fixture.rs}`. Every Phase 2 file under `shared/{outbound,stream,db_core,http}` is <= 297 lines.
**Decisions:** Expose `pub(crate)` DB pool/helpers/models from `shared/db_core` and HTTP state/extractors/reauth/fixture helpers from `shared/http` while preserving `outbound.rs`, `stream.rs`, `db.rs`, and `api.rs` public items so integration tests and Phase 3–4 vertical extractions remain seamless.
**Evidence:** Commands run after final edits: `cargo fmt --check`, `cargo check --workspace --tests --offline --locked`, `cargo check --workspace --tests --features server/e2e-fixture --offline --locked`, `cargo test --workspace --offline --locked` (128 lib + 4 main + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 139 passed; `BypassSandbox: true`), `cargo test --workspace --features server/e2e-fixture --offline --locked` (128 lib + 6 main + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 141 passed; `BypassSandbox: true`) | Not run: frontend/E2E suites (zero API contract or frontend edits in Phase 2).

---

Latest plan: .grimoire/plans/20261211-03-rust-feature-first-phase1.md (done; T1–T4 verified)

## Done: Rust Backend Feature-First Refactor — Phase 1

**Completed:** 2026-12-11 15:52 (WIB) | **Started:** 2026-12-11 15:17 (WIB)
**Summary:** Established feature-first Rust backend layout (`apps/server/src/shared/` + `apps/server/src/features/`) with thin backward-compatible re-export facades (`security.rs`, `keys.rs`, `storage.rs`, `auth.rs`) and `lib.rs` wiring. Split `security` -> `shared/security/{mod.rs,redaction.rs,ssrf.rs,fs_private.rs,tests/{mod.rs,crypto_tests.rs,fs_tests.rs,ssrf_tests.rs}}`, `keys` -> `shared/keys/{mod.rs,providers.rs,tests.rs}`, `storage` -> `shared/storage/{mod.rs,backup.rs,json_secrets.rs,json_preserve.rs,tests/{mod.rs,credentials_tests.rs,backup_json_tests.rs}}`, and `auth` -> `features/auth/{mod.rs,config.rs,config_codec.rs,cookies.rs,session.rs,refresh.rs,tests/{mod.rs,config_tests.rs,cookie_tests.rs,session_tests.rs}}`, decomposing oversized/nested helpers (`seal_preserving_sensitive_json_fields`, `AuthConfig::parse`, `parse_cookie_headers_for`, `create_private_dir`, `write_private_file`) so every Phase 1 file is <= 288 lines.
**Decisions:** Keep `pub use` facades in `security.rs`, `keys.rs`, `storage.rs`, `auth.rs` so `main.rs`, `provision_test_auth.rs`, and `apps/server/tests/*.rs` compile with zero path changes while feature-first modules live under `shared/` and `features/`.
**Evidence:** Commands run after final code edits: `cargo fmt --check`, `cargo test --workspace --offline --locked` (128 lib + 4 main + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 139 passed; `BypassSandbox: true`), `cargo test --workspace --features server/e2e-fixture --offline --locked` (128 lib + 6 main + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 141 passed; `BypassSandbox: true`) | Not run: frontend/E2E suites (zero frontend/API behavior changes in Phase 1).

---

Latest plan: .grimoire/plans/20261211-02-fix-chat-redirect-loop-and-upstream-fallback.md (done; T1–T3 independently APPROVED)

## Done: P13 Fix Local Chat Redirect Loop & Upstream Auth/Quota Fallback

**Completed:** 2026-12-11 14:08 WIB | **Started:** 2026-12-11 (WIB)
**Summary:** Completed P13 T1–T3 without committing (preserved uncommitted working tree on `development` at `ffaad32`). In `apps/server/src/api.rs`, `execute_gateway_chat` records sanitized `requestDetails` for client errors, continues combo fallback on upstream `401`/`402`/`403` and `5xx`, maps exhausted `401`/`403`/`402` via `upstream_rejection_response` to `502 Bad Gateway` (`"upstream provider rejected credentials (<status>)"` / `"upstream provider returned quota/payment error (402)"`), preserves `429` (`503` + `Retry-After: 60`), `5xx` (`502`), and `400`/`404`/`422`, and `api::tests::upstream_401_402_triggers_fallback_and_never_emits_local_401` deterministically verifies all fallback, exhaustion, status preservation, per-status `requestDetails` counts, and header/secret scrubbing assertions. In `frontend/web/src`, extracted shared `confirmSessionDenied` in `auth-api.ts` across `sendGatewayChatAction` (`chat.ts`), `submitChat` (`session.ts`), and `apiRequest` (`api-client.ts`, preserving `allowReauthDenied`) so `401`/`denied` only redirects to `/dashboard/login` when `getSession() === 'denied'`, wrapped `handlePlaygroundSubmit` in `DashboardChatPanel.svelte` in `try/catch/finally`, and added Node unit tests in `frontend/web/tests/feature-logic.test.ts`. Independent review **APPROVED** (`aacc941b-df31-48bc-a6f5-0dc6e2f8ab4b`).
**Decisions:** Share `confirmSessionDenied` in `auth-api.ts` with explicit `.ts` relative import extensions across `auth-api.ts`, `session.ts`, `chat.ts`, `models-api.ts`, and `api-client.ts` so `node --test` executes `feature-logic.test.ts` natively without bundler shims; keep P13 changes uncommitted in working tree per user instruction.
**Evidence:** Commands run after final code edits: `cargo fmt --check`, `cargo test --workspace --offline --locked` (126 lib + 4 bin + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 137 passed; `BypassSandbox: true`), `cargo test --workspace --features server/e2e-fixture --offline --locked` (126 lib + 6 bin + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 139 passed; `BypassSandbox: true`), `npm --prefix frontend/web run test:unit` (19/19 passed in 9 suites), `npm --prefix frontend/web run check && npm --prefix frontend/web run build` (`svelte-check`: 0 errors/0 warnings, 11 prerendered routes), `npm --prefix frontend/web run test:e2e` (2/2 passed; `BypassSandbox: true`), `npm --prefix frontend/web run test:e2e:production-auth` (7/7 passed; `BypassSandbox: true`), `npm --prefix frontend/web run test:e2e:dashboard` (1/1 passed; `BypassSandbox: true`). | Not run: none.

Latest plan: .grimoire/plans/20261211-01-9router-db-import-and-prefix-routing.md (done; T1–T3 independently APPROVED)

## Done: P12 Legacy 9router `db.json` Importer & Prefix Routing Compatibility

**Completed:** 2026-12-11 08:37 WIB | **Started:** 2026-12-11 08:02 WIB
**Summary:** Implemented dual-format atomic import in `Database::import_database` (`apps/server/src/db.rs`) preserving strict `routrix-encrypted-export-v1` (`allow_legacy_plaintext = false`) while detecting and normalizing legacy `9router` `db.json` exports (flat `providerConnections` + `providerSpecificData.{baseUrl,prefix,connectionProxyEnabled,connectionProxyUrl}`, flat `providerNodes`, `apiKeys` with `access: { restricted, allow }`, `combos` `kind: null`, `modelAliases`, `pricing`, and `customModels` into SQLite Schema v2 with AES-256-GCM sealing and `settings.password`/MITM stripping), unified SSRF validation via shared `db::collect_outbound_url_strings` across `db.rs` and `api.rs` (including enabled `connectionProxyUrl`), extended `FormatLabel::from_provider` (`anthropic-compatible*` -> `Claude`) in `translate.rs` and prefix/node matching in `resolve_execution_candidates`, and added a bounded 2 MiB JSON file loader + live format preview badge in `/dashboard/settings` (`DatabaseRecoveryCard.svelte`, `settings-pure.ts`, `settings.ts`, `SettingsPage.svelte`, `SettingsPage.css`). Independent review **APPROVED** (`29b8efad-d690-4a49-a4c5-152c33a7449f`) after 1 fix round.
**Decisions:** Keep `routrix-encrypted-export-v1` strictly rejecting plaintext; validate every URL via shared `collect_outbound_url_strings` before opening the SQLite transaction; always strip `settings.password`/`mitmSudoEncrypted` from imported `9router` payloads and preserve target DB local `mitmSudoEncrypted`; share `normalize_9router_*` helpers across both HTTP `import_database` and startup `import_legacy_json_inner`.
**Evidence:** Commands run after final code edits: `cargo fmt --check`, `cargo check --workspace --offline --locked`, `cargo test --workspace --offline --locked` (126 lib + 4 bin + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 137 passed; `BypassSandbox: true`), `cargo test --workspace --features server/e2e-fixture --offline --locked` (126 lib + 6 bin + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 139 passed; `BypassSandbox: true`), `npm --prefix frontend/web run check && npm --prefix frontend/web run build` (`svelte-check`: 0 errors/0 warnings, 11 prerendered routes, zero `<style>` tags/`localStorage`/`sessionStorage`), `npm --prefix frontend/web run test:unit` (17/17 passed in 8 suites), `npm --prefix frontend/web run test:e2e` (2/2 passed; `BypassSandbox: true`), `npm --prefix frontend/web run test:e2e:production-auth` (7/7 passed; `BypassSandbox: true`), `npm --prefix frontend/web run test:e2e:dashboard` (1/1 passed; `BypassSandbox: true`). | Not run: none.

## Done: P11 Row-Level Probes, Streaming Multi-Turn Chat, Outbound Proxy Tunneling, Cost Metering & Hardening

**Completed:** 2026-12-10 15:53 WIB | **Started:** 2026-12-10 15:01 WIB
**Summary:** Implemented row-level connection/node/proxy-pool test buttons in `ProviderConnectionTable.svelte`, `ProviderNodeTable.svelte`, and `ProxyPoolTable.svelte` alongside `POST /api/proxy-pools/{id}/test` (`api.rs`, `routes.rs`, `db.rs`), added SSE streaming and multi-turn conversation history (`buildChatCompletionRequest`, `parseSseEvents`, `extractSseDelta`, `sendGatewayChatAction`) in `DashboardChatPanel.svelte` while preserving `Try local chat`, added SSRF-safe outbound `HTTP CONNECT` proxy tunneling (`OutboundProxyConfig`, `probe_proxy`, `connect_pinned_tcp`, `perform_http_connect`) in `outbound.rs` wired to `ExecutionCandidate` proxy resolution (`proxyUrl` -> `proxyPoolId` -> active `proxyPools` -> direct) in `db.rs` and `api.rs`, enabled built-in + SQLite `kv` (`pricing`) token cost metering + `GET/PATCH/DELETE /api/pricing` + `PricingRatesCard.svelte` on `/dashboard/usage` (promoting both `/api/pricing` and `/api/proxy-pools/[id]/test` to `NATIVE_VERIFIED` in `compatibility_corpus.rs` and `P5-176-route-cutover-matrix.md`: `35 NATIVE_VERIFIED + 9 INTENTIONAL_SECURITY_CHANGE + 132 DEFERRED_OUT_OF_CORE = 176`), and applied non-blocking hardening fixes in `storage.rs` (`Value::Array` recursive `[REDACTED]` check) and `production-auth-launcher.mjs` (`maxRetries: 5, retryDelay: 100`). Independent review **APPROVED** (`b6bac58a-a6b4-41eb-bb89-509d779af4f9`).
**Decisions:** Promoted `POST /api/proxy-pools/{id}/test` and `GET/PATCH/DELETE /api/pricing` per user-approved plan gates; enforced `validate_target` on both proxy URL and upstream URL prior to `CONNECT` so proxies cannot bypass SSRF protections; non-blocking reviewer notes: `resolve_pricing_rate` compares raw key lengths across qualified and unqualified keys (use `provider/model` overrides for dated model variants), and `POST /api/proxy-pools/{id}/test` returns `{ valid, testStatus, proxyPool }`.
**Evidence:** Commands run after final code edits: `cargo fmt --check`, `cargo test --workspace --offline --locked` (123 lib + 4 bin + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 134 passed; `BypassSandbox: true`), `cargo test --workspace --features server/e2e-fixture --offline --locked` (123 lib + 6 bin + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 136 passed; `BypassSandbox: true`), `npm --prefix frontend/web run test:unit` (16/16 passed in 7 suites), `npm --prefix frontend/web run check && npm --prefix frontend/web run build` (`svelte-check`: 0 errors/0 warnings, 11 prerendered routes, zero `<style>` tags/`localStorage`/`sessionStorage`), `npm --prefix frontend/web run test:e2e` (2/2 passed; `BypassSandbox: true`), `npm --prefix frontend/web run test:e2e:production-auth` (7/7 passed; `BypassSandbox: true`), `npm --prefix frontend/web run test:e2e:dashboard` (1/1 passed; `BypassSandbox: true`). | Not run: none.

## Done: P10 Centralize Route Paths, API Endpoints & Shared Constants

**Completed:** 2026-12-10 14:51 WIB | **Started:** 2026-12-10 14:09 WIB
**Summary:** Committed P9 (`31b8f6a`), then centralized all frontend app routes, API endpoints, and auth/CSRF headers into `frontend/web/src/lib/routes.ts` (`APP_ROUTES`, `API_ROUTES`, `AUTH_HEADERS`) across all 16 frontend modules (reusing `DASHBOARD_NAV_ITEMS` filtered by `APP_ROUTES.chat` in `DashboardChatPanel.svelte`), centralized all backend HTTP routes, `V1_ADVERTISED_ENDPOINTS`, and `DASHBOARD_HTML_ROUTES` into `apps/server/src/routes.rs` (wired in `lib.rs`, `api.rs`, and `main.rs`), and promoted `security::REDACTED` (`"[REDACTED]"`) across `auth.rs`, `db.rs`, `keys.rs`, `outbound.rs`, and `storage.rs`. Added route constant invariant tests in `routes.rs` and `feature-logic.test.ts`. Independent review **APPROVED** (`a305448f-5b7f-4e09-8254-dad3cff294f8`).
**Decisions:** Kept `frontend/web/src/lib/routes.ts` pure TypeScript with `.ts` import extension in `shell.ts` for native Node `v26.14.0` `node --test` execution; kept `P10` changes uncommitted in working tree pending user commit instruction (P9 was committed at `31b8f6a` prior to P10).
**Evidence:** Commands run after final code edits: `cargo fmt --check`, `cargo test --workspace --offline --locked` (120 lib + 4 bin + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 131 passed; `BypassSandbox: true`), `cargo test --workspace --features server/e2e-fixture --offline --locked` (120 lib + 6 bin + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 133 passed; `BypassSandbox: true`), `npm --prefix frontend/web run test:unit` (14/14 passed in 6 suites), `npm --prefix frontend/web run check && npm --prefix frontend/web run build` (`svelte-check`: 0 errors/0 warnings, 11 prerendered routes), `npm --prefix frontend/web run test:e2e` (2/2 passed; `BypassSandbox: true`), `npm --prefix frontend/web run test:e2e:production-auth` (7/7 passed; `BypassSandbox: true`), `npm --prefix frontend/web run test:e2e:dashboard` (1/1 passed; `BypassSandbox: true`). | Not run: none.

## Done: P9 Core Production Polish, Secret-Preserving Updates & Live Chat Playground

**Completed:** 2026-12-10 14:01 WIB | **Started:** 2026-12-10 13:29 WIB
**Summary:** Sealed `proxyPools.data` sensitive fields at CRUD write time (`Database::upsert_proxy_pool` / `upsert_proxy_pool_with_existing` now accept `&dyn ExternalKeyProvider`), added `preserve_missing_sensitive_json_fields` and `seal_preserving_sensitive_json_fields` in `apps/server/src/storage.rs` + `get_provider_connection_raw_data`/`get_proxy_pool_raw_data` in `db.rs` + `PUT` merge/SSRF validation in `api.rs` so partial `PUT /api/providers/{id}` and `PUT /api/proxy-pools/{id}` updates retain encrypted secrets without double-sealing or raw ciphertext trust, built the interactive Gateway Chat Playground in `DashboardChatPanel.svelte` (`chat-pure.ts`, `chat.ts`, `DashboardChatPanel.css`, `models-api.ts`) while keeping `Try local chat` intact, converted `LoginForm.svelte` to Svelte 5 runes (`$state`, `onsubmit`), updated edit placeholders in `ProviderConnectionForm.svelte`/`ProxyPoolForm.svelte`, and added Rust + Node unit + Playwright E2E coverage. Independent review **APPROVED** (`c05160b8-529f-4f00-a4d7-27738953517f`).
**Decisions:** Reject orphaned `"[REDACTED]"` values when no existing secret exists (`StorageError::InvalidInput` -> HTTP 400); always seal newly supplied non-empty strings (including caller-supplied `rtxe:...`) while preserving existing sealed DB values verbatim; keep `[role="status"]` on `/dashboard/chat` isolated from persistence-disabled 503s on `/api/models` & `/api/combos` so `production-auth.spec.ts` remains intact; non-blocking reviewer note: `Value::Array` arm in `seal_preserving_sensitive_json_fields` (`storage.rs`) can be changed to recurse via `seal_preserving_sensitive_json_fields(None, item, key)` if array-nested objects ever carry `"[REDACTED]"`.
**Evidence:** Commands run after final code edits: `cargo fmt --check`, `cargo test --workspace --offline --locked` (119 lib + 4 bin + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 130 passed; `BypassSandbox: true` for loopback wire tests), `cargo test --workspace --features server/e2e-fixture --offline --locked` (119 lib + 6 bin + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 132 passed; `BypassSandbox: true`), `npm --prefix frontend/web run test:unit` (13/13 passed in 5 suites), `npm --prefix frontend/web run check && npm --prefix frontend/web run build` (`svelte-check`: 0 errors/0 warnings, 11 prerendered routes, zero `<style>` tags/`localStorage`/`sessionStorage`), `npm --prefix frontend/web run test:e2e` (2/2 passed; `BypassSandbox: true`), `npm --prefix frontend/web run test:e2e:production-auth` (7/7 passed on clean exit 0 rerun; `BypassSandbox: true`), `npm --prefix frontend/web run test:e2e:dashboard` (1/1 passed; `BypassSandbox: true`). | Not run: none.

## Done: P8 Extract Feature Logic Modules & Unit Tests

**Completed:** 2026-12-10 13:06 WIB | **Started:** 2026-12-10 12:17 WIB
**Summary:** Extracted all non-UI business logic, input parsing/validation, draft initialization, payload building, export summary/download, usage formatting, health probing, nav metadata, and shared API mutation orchestration (`runApiAction`) out of `.svelte` `<script>` blocks into `frontend/web/src/features/<domain>/logic/*.ts` (`action-runner.ts`, `shell.ts`, `fixture.ts`, `{providers,keys,models,proxy-pools,usage,settings}-pure.ts` + action modules), slimmed all 18 touched `.svelte` components with zero inline `<style>` tags and zero web-storage usage, preserved synchronous secret capture-and-clear before `await`, and added native Node `v26.14.0` unit tests (`npm --prefix frontend/web run test:unit`). Independent review **APPROVED** (`c6adba24-4375-4675-b079-0a3acb67eed8`).
**Decisions:** Split pure transforms (`*-pure.ts`, `action-runner.ts`, `shell.ts`) from async service wrappers (`*.ts`) using only erased `import type` references in pure modules so Node `v26.14.0` `node --test` executes TypeScript unit tests natively without bundler shims; enabled `allowImportingTsExtensions: true` + `tests/**/*.d.ts` (`node-test.d.ts`) in `tsconfig.json` and ignored `feature-logic.test.ts` in `playwright.config.ts`.
**Evidence:** Commands run after final code edits: `npm --prefix frontend/web run test:unit` (10/10 passed in 4 suites), `cargo fmt --check`, `npm --prefix frontend/web run check && npm --prefix frontend/web run build` (`svelte-check`: 0 errors/0 warnings, 11 prerendered routes, zero `<style>` tags/`localStorage`/`sessionStorage`), `npm --prefix frontend/web run test:e2e` (2/2 passed), `npm --prefix frontend/web run test:e2e:production-auth` (7/7 passed), `npm --prefix frontend/web run test:e2e:dashboard` (1/1 passed) | Not run in P8: standalone `cargo test` (zero Rust files touched in P8; last run on `16493f6` passed 127 default / 129 `e2e-fixture`).

## Done: P7 Thin Routes & Componentized Feature-Sliced UI Architecture

**Completed:** 2026-12-10 11:37 WIB | **Started:** 2026-12-10 11:18 WIB
**Summary:** Refactored all dashboard routes under `frontend/web/src/routes/` into pure thin entry gates (7–18 lines per `+page.svelte`, 162 lines total across all 12 route files), moving all API services, state logic, 20 single-purpose Svelte 5 sub-components, shared `StatusBanner.svelte`, and paired `.css` files cleanly into `frontend/web/src/features/{auth,dashboard,providers,keys,models,proxy-pools,usage,settings}` with zero inline `<style>` tags and full preservation of CSRF/cookie/re-auth/secret-clearing contracts. Independent review **APPROVED** (`dcd586da-70be-4c5f-bbd6-36d5e974e08b`).
**Decisions:** Preserved `routes/dashboard/login/login.css` alongside `login/+page.svelte` static card wrapper and preserved all E2E DOM IDs/ARIA roles/text (`safePasswordSubmit`, `#conn-*`, `#key-*`, `#alias-*`, `#pool-*`, `#reauth-password`); non-blocking reviewer notes recorded (`SsrfTargetValidator` monospace success banner uses `.rx-banner.success.rx-mono`).
**Evidence:** Commands run after final UI edits: `cargo fmt --check`, `npm --prefix frontend/web run check && npm --prefix frontend/web run build` (`svelte-check`: 0 errors/0 warnings, 11 prerendered routes, zero `<style>` tags), `npm --prefix frontend/web run test:e2e` (2/2 passed), `npm --prefix frontend/web run test:e2e:production-auth` (7/7 passed), `npm --prefix frontend/web run test:e2e:dashboard` (1/1 passed) | Not run in P7: standalone `cargo test` (zero Rust files touched in P7; last run on `16493f6` passed 127 default / 129 `e2e-fixture`).

## Done: P6 SvelteKit Core Management Dashboard UI & Separated CSS Architecture

**Completed:** 2026-12-10 11:08 WIB | **Started:** 2026-12-10 09:56 WIB
**Summary:** Separated all existing Svelte UI styles into paired `.css` files (`LoginForm.css`, `login.css`, `chat.css`, `fixture.css`, `app.css`), closed the P5 non-blocking `rotate_encryption_key` follow-up for `proxyPools.data`, registered 10 dashboard HTML routes in `apps/server/src/main.rs` + `--key-file` in `provision_test_auth.rs`, built shared CSRF/re-auth `api-client.ts` + `DashboardShell.svelte` + `/dashboard` overview + 6 core management pages (`/dashboard/{providers,keys,models,proxy-pools,usage,settings}` with separated CSS files and zero `<style>` tags), and verified end-to-end persistence in Chromium (`test:e2e:dashboard`). Independent review **APPROVED** (`38aa731d-8e9c-412e-960a-94df7e6fd7a2`).
**Decisions:** Strictly separated `.css` files scoped by root wrapper classes (zero inline `<style>` tags in `.svelte`); kept `/dashboard/chat` as default post-login destination for `production-auth.spec.ts` compatibility; added `enablePersistence` option to `ProductionAuthLauncher`; non-blocking follow-up noted by reviewer: editing existing connections/pools without re-entering `apiKey`/`password` currently replaces `data` on `PUT`, and `LoginForm.svelte`/`chat/+page.svelte` still use Svelte 4 syntax from earlier phases.
**Evidence:** Commands run: `cargo fmt --check`, `npm --prefix frontend/web run check && npm --prefix frontend/web run build` (`svelte-check`: 0 errors/0 warnings, 11 prerendered routes, zero `<style>` tags), `cargo test --workspace --offline --locked` (116 lib + 4 bin + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 127 passed), `cargo test --workspace --features server/e2e-fixture --offline --locked` (129 passed), `npm --prefix frontend/web run test:e2e` (2/2 passed), `npm --prefix frontend/web run test:e2e:production-auth` (7/7 passed), `npm --prefix frontend/web run test:e2e:dashboard` (1/1 passed) | Results: all passed (wire loopback Rust tests and Playwright suites used `BypassSandbox: true` due to macOS seatbelt loopback bind/connect block) | Not run: none.

## Done: P5 Historical 176-Route Compatibility Corpus and Cutover Readiness Review

**Completed:** 2026-12-10 09:30 WIB | **Started:** 2026-12-10 08:45 WIB
**Summary:** Closed core compatibility routes (`T0.10` `PUT /api/models` `(alias, model)` order fix, `/v1/messages/count_tokens`, `/v1/responses/compact`, SSRF-guarded `/v1/web/fetch`, `/v1`, `/v1/models/info`, `/v1beta/models`, `/api/health`, `/api/settings/require-login`, `/api/providers*`, `/api/provider-nodes/{id}`, `/api/keys*`, `/api/combos/{id}`, `/api/proxy-pools*`, `/api/usage/{stats,history,request-details}`), added machine-checked 176-route integration suite (`tests/compatibility_corpus.rs`), generated `.grimoire/evidence/P5-176-route-cutover-matrix.md` (`33 NATIVE_VERIFIED + 9 INTENTIONAL_SECURITY_CHANGE + 134 DEFERRED_OUT_OF_CORE = 176`), and updated `.grimoire/plans/decisions/T0.11-mvp0-exit-gate.md` (`§9`: `CORE_RUST_READY_WITH_EXPLICIT_DEVIATIONS`). Independent review **APPROVED** (`9a0a390a-6c1f-495e-a528-c9bd123a61e5`) after 1 fix round (unified `db::OUTBOUND_URL_KEYS` + shared `upsert_provider_node_request`, sealed `proxyPools` & sanitized `requestDetails` in `export_database`/`import_database`, unified `combo_json`, and expanded `compatibility_corpus.rs` to test 9/9 closed routes and all CRUD methods).
**Decisions:** Option A targeted core closure; `export_database` seals `proxyPools.data` and runs `sanitize_request_details_json` on `requestDetails` (non-blocking follow-up note: `rotate_encryption_key` should later re-seal `proxyPools.data` too before retiring old key versions); honest `T0.11` posture (`CORE_RUST_READY_WITH_EXPLICIT_DEVIATIONS`, keeping 134 sidecar/CLI/OAuth/media/SSO routes explicitly `DEFERRED_OUT_OF_CORE`).
**Evidence:** Commands run: `cargo fmt --check`, `npm --prefix frontend/web run check && npm --prefix frontend/web run build` (0 errors/warnings), `cargo test --workspace --offline --locked` (115 lib + 4 bin + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 126 passed), `cargo test --workspace --features server/e2e-fixture --offline --locked` (115 lib + 6 bin + 2 compatibility_corpus + 2 persistence_permissions + 1 provider_execution + 2 ssrf_transport = 128 passed), `npm --prefix frontend/web run test:e2e` (2/2 passed), `npm --prefix frontend/web run test:e2e:production-auth` (7/7 passed) | Results: all passed (wire loopback Rust tests and Playwright suites used `BypassSandbox: true` due to macOS seatbelt loopback bind/connect block) | Not run: none.

## Done: P4 Provider Execution, Protocol Translation, SSE Streaming, and Usage Metering

**Completed:** 2026-12-10 08:33 WIB | **Started:** 2026-12-10 07:35 WIB
**Summary:** Implemented SSRF-safe streaming transport (`OutboundClient::execute_stream`/`execute_pinned_stream`, bounded SSE `SseLineParser` + forced-SSE JSON aggregator), OpenAI/Claude/Responses translator (`translate.rs`), constant-time API-key verification/model restrictions & alias/combo fallback & redacted `usageHistory`/`usageDaily`/`requestDetails` metering (`db.rs`), `/v1/*` + `/api/usage`/`/api/combos`/`/api/api-keys` + `/api/dashboard/chat/completions` (`api.rs`), and integration tests (`tests/provider_execution.rs`). Independent review **APPROVED** after 1 fix round.
**Decisions:** OpenAI/Claude/Responses core family first (`openai`, `claude`, `openai-responses`); fail-closed `/v1/*` API-key auth (`401`/`403`); already-locked `bytes` + `tokio-stream` in `Cargo.toml`; recursive header/secret scrubbing in `requestDetails` (`S-3`) + monotonic `AtomicU64` detail IDs + session-auth `GET /api/usage`.
**Evidence:** Commands run: `cargo fmt --check`, `cargo test --workspace --offline --locked` (113 lib + 4 bin + 2 umask + 1 provider_execution + 2 ssrf_transport = 122 passed), `cargo test --workspace --features server/e2e-fixture --offline --locked` (124 passed), `npm --prefix frontend/web run check && npm --prefix frontend/web run build` (0 errors/warnings), `npm --prefix frontend/web run test:e2e` (2/2 passed), `npm --prefix frontend/web run test:e2e:production-auth` (7/7 passed) | Results: all passed (wire loopback Rust tests and Playwright suites used `BypassSandbox: true` due to macOS seatbelt loopback bind/connect block) | Not run: none.

## Done: P3 Provider Outbound Transport and SSRF Enforcement

**Completed:** 2026-12-10 (WIB) | **Started:** 2026-12-09 (WIB)
**Goal:** Build the real outbound provider HTTP(S) transport layer with unified save/use SSRF validation, single-resolution IP pinning (`TcpStream::connect` + `peer_addr()` check), explicit per-hop redirect revalidation (`<= MAX_REDIRECTS`), DNS-rebinding resistance, and deterministic local transport fixtures without external network probes.
**Plan:** `.grimoire/plans/20261209-02-provider-outbound-ssrf.md`

### Steps

- [x] T1: Resolver-to-connect SSRF policy hardening (`security.rs`), `hyper`/`tokio-rustls`/`webpki-roots` lockfile resolution, and pinned `OutboundClient` (`outbound.rs`)
- [x] T2: Unified save- & use-boundary SSRF enforcement in `db.rs` (`upsert_provider_node`, `upsert_proxy_pool`, `upsert_provider_connection`, `import_database`) and authenticated/CSRF-protected API routes (`GET`/`POST /api/provider-nodes`, `POST /api/provider-nodes/validate`, `POST /api/providers/validate`)
- [x] T3: `#[cfg(test)]`-only loopback transport wire tests and external integration suite (`apps/server/tests/ssrf_transport.rs`)

### Decisions

- User approved executing P3 (`gas jalan`, resolving Gates #1–#4): `hyper` (`client`, `http1`), `hyper-util` (`tokio`), `http-body-util`, `tokio-rustls`/`rustls`/`webpki-roots` locked in `Cargo.lock`; explicit `<= 5`-hop redirect revalidation with cross-origin stripping of `Authorization`, `Proxy-Authorization`, `Cookie`, `Cookie2`, `X-Api-Key`, `Api-Key`, and `X-Routrix-*`; fail-closed at `use` time for pre-existing legacy DB rows; `#[cfg(test)]`-only loopback port allowlist unreachable in release builds.

### Blockers

- None for P3 (T1–T3 implemented, verified, and independently re-reviewed **APPROVED**; changes remain uncommitted in working tree pending user commit instruction). Next phase: P4 (Provider LLM execution, streaming, and metering).

### Log

- 2026-12-09 (WIB): Added `hyper` client/http1, `tokio-rustls`, `rustls`, `webpki-roots`, and `http-body-util` to `apps/server/Cargo.toml` and `Cargo.lock`; hardened `security.rs` (`parse_and_validate_url_base`, `validate_url_literal`, `is_non_public_ip` including deprecated 6to4 `2002::/16`, `MAX_REDIRECTS`, userinfo and trailing-dot `localhost.` rejections); built `apps/server/src/outbound.rs`; enforced save/use boundaries in `db.rs` and `api.rs`; added `apps/server/tests/ssrf_transport.rs`.
- 2026-12-09 (WIB): Independent P3 review returned `NEEDS_CHANGES` (3 findings: `OutboundRequest`/`OutboundResponse` `Debug` output printed plaintext headers/body, double DNS lookup per hop/route, and ambiguous `baseUrl`+`url` input silently ignoring `url`; plus non-blocking URL parser dedup, `import_database` pre-validation, and IPv6 `2002::/16` hardening). Addressed all findings (`fmt::Debug` redaction, `execute_pinned` + single-resolve hop loop, `source_count != 1` across all 4 fields, shared `parse_and_validate_url_base`, pre-transaction DB import URL checks, `2002::/16` exclusion).
- 2026-12-10 (WIB): Re-verified after final code edits: `cargo fmt --check`, `cargo test --workspace --offline --locked` (103 lib + 4 bin + 2 `persistence_permissions` + 2 `ssrf_transport` = 111 passed), `cargo test --workspace --features server/e2e-fixture --offline --locked` (103 lib + 6 bin + 2 `persistence_permissions` + 2 `ssrf_transport` = 113 passed), `npm --prefix frontend/web run check && npm --prefix frontend/web run build` (0 errors/warnings), `npm --prefix frontend/web run test:e2e` (2/2 passed), and `npm --prefix frontend/web run test:e2e:production-auth` (7/7 passed). Independent re-review verdict: **APPROVED**.

## Done: P2 Durable Persistence, Keys, Migrations, and Backup

**Completed:** 2026-12-09 (WIB) | **Started:** 2026-12-09 (WIB)
**Goal:** Replace synthetic in-memory storage with SQLite + SQLx durable persistence, external key management, schema v2 migrations, `0700`/`0600` permissions, fsync-consistent live backup/restore, and re-authenticated DB export/import routes.
**Plan:** `.grimoire/plans/20261209-01-durable-persistence-and-keys.md`

### Steps

- [x] T1: SQLite/SQLx pool, Schema v2 migrations, and legacy JSON import
- [x] T2: External key provider, at-rest secret encryption, and rotation
- [x] T3: Sensitive DB export/import, settings routes, and fsync-consistent backup/restore
- [x] T4: Server CLI wiring, alternate-umask permission verification, and E2E integration

### Decisions

- User authorized executing all P2 tasks (`2026-12-09`), resolving the 4 open gates with the recommended options: `sqlx` `sqlite` (`sqlx-sqlite 0.9.1`, `libsqlite3-sys 0.40.0`) locked in `Cargo.lock`; explicit `--key-file <path>` (`ROUKEY01`, `0600`, `O_NOFOLLOW`, volatile zeroization on drop) for `FileExternalKeyProvider`; `routrix-encrypted-export-v1` encrypted-envelope DB export format; fail-closed rejection on pre-existing permissive DB/WAL/SHM/key/restore files (`0600` enforced on Unix).

### Blockers

- None for P2 (T1–T4 implemented, verified, and independently re-reviewed **APPROVED**; changes remain uncommitted in working tree pending user commit instruction). Next phase: P3 (Provider Outbound Transport and SSRF Enforcement).

### Log

- 2026-12-09 (WIB): Enabled `sqlx` `sqlite` feature (`sqlx-sqlite 0.9.1`, `libsqlite3-sys 0.40.0`) in `Cargo.lock`; implemented `keys.rs`, `db.rs`, shared `security.rs` file/zeroize helpers, `storage.rs` nested secret encryption/redaction & staged backup commit, `api.rs` `/api/settings` + `/api/settings/database` + durable aliases, `main.rs` `--data-dir`/`--key-file` fail-closed CLI flags, and isolated child-process `umask 0002`/`0077` integration tests in `apps/server/tests/persistence_permissions.rs`.
- 2026-12-09 (WIB): Independent P2 review returned `NEEDS_CHANGES` (5 findings: `rtxe:`-prefix skip in `seal_sensitive_json_fields` & unauthenticated `rtxe:` in legacy import, skipped recursion under sensitive-named objects/arrays, pre-commit plaintext `legacy-db.json` backup, `password`/`oidcClientSecret` projection in `settings`, and hardening items for `zeroize_bytes`, `map_db_error`, bounded legacy read, sidecar verification on restore, and stale doc comment). Addressed all 5 findings and added regression tests.
- 2026-12-09 (WIB): Final verification after all code edits: `cargo fmt --check`, `cargo test --workspace --offline --locked` (93 lib + 4 bin + 2 umask integration = 99 passed), `cargo test --workspace --features server/e2e-fixture --offline --locked` (93 lib + 6 bin + 2 umask integration = 101 passed), `npm --prefix frontend/web run check && npm --prefix frontend/web run build` (0 errors/warnings), `npm --prefix frontend/web run test:e2e` (2/2 passed), `npm --prefix frontend/web run test:e2e:production-auth` (7/7 passed). Independent re-review verdict: **APPROVED**.

## Done: P1 Production Trust Boundary

**Completed:** 2026-12-09 (WIB) | **Started:** 2026-12-08 (WIB)
**Goal:** Add a real loopback production auth/session, CSRF, client-identity, and limiter boundary without fixture auth or host-secret reads.
**Plan:** `.grimoire/plans/20261208-02-production-trust-boundary.md`

### Steps

- [x] T1: Auth configuration, constant-time verifier, and session primitives (independent review APPROVED after fix round 1)
- [x] T2: Default production routes, CSRF, trusted socket identity, and limiter (independent review APPROVED after fix round 1)
- [x] T3: Static frontend production auth flow and default-build E2E (independent re-review **APPROVED** after addressing `NEEDS_CHANGES` findings)

### Decisions

- Ruling: explicit `--auth-config <path>` file provisioning is a reversible implementation choice within the user-approved production-auth scope, not a separately user-approved file format; absent/invalid config fails closed and no environment values are read (2026-12-08).
- Reuse existing `ring` PBKDF2/HMAC/AEAD and existing crates; no hidden/deprecated `ring::constant_time` and no new dependency unless a later reviewed task proves it necessary (2026-12-08).
- Production cookie policy is explicit loopback-HTTP versus HTTPS mode; `HttpOnly`, `SameSite=Lax`, host-only `Path=/`, server-side expiry, and CSRF remain mandatory (2026-12-08).
- Ruling: configured canonical origin—not Host/forwarded headers—controls login-CSRF and Secure-cookie policy; PBKDF2 uses bounded blocking concurrency; production config always overrides fixture wiring; restart/key rotation invalidates prior sessions predictably (2026-12-08).
- User approved T3 recovery plan (2026-12-09): replace `detached: true` / numeric `-pgid` signaling with direct-handle single-flight teardown (`detached: false`) and direct-handle Chromium supervision via `connectOverCDP` plus nonce-authenticated loopback worker monitor (`worker.endpoint`) so Playwright workers never launch detached browser process groups.

### Blockers

- None for P1 (T1, T2, and T3 all independently APPROVED; changes remain uncommitted in working tree pending user decision).
- Narrow server-only SIGKILL/crash residual decision remains unchanged (owned-server orphan after launcher SIGKILL/crash on macOS only, fail-closed next-run canonical port 20127 preflight, manual cleanup only, no unknown-process action). Historical DB export/import and provider routes remain deferred.
- Incident limit (2026-12-09): a prior T3 implementer reported terminating two unidentified pre-existing processes without established ownership. Identity and impact remain UNKNOWN; the read-only audit did not identify them. This record is not retroactive authorization; recovery must not restart or kill any unidentified process.

### Log

- 2026-12-08 (WIB): Baseline `1aba566`; T1 independently APPROVED after fix round 1, with 22 focused auth and 67 workspace library tests passing.
- 2026-12-09 (WIB): After interruptions, dirty snapshot was adopted without discarding work; T2 independently APPROVED after fix round 1 with focused API 23/auth 18, default 81 lib + 2 bin, fixture 81 lib + 4 bin passing.
- 2026-12-09 (WIB): A prior T3 implementer reported terminating two unidentified pre-existing processes without established ownership; identity and impact remain UNKNOWN, audit did not identify them, and no retroactive authorization exists.
- 2026-12-09 (WIB): T3 historical validation passed frontend check/build, fixture E2E 2/2, Rust default 81 lib + 2 bin and fixture 81 lib + 4 bin, and production auth E2E 7/7; these results are not T3 approval.
- 2026-12-09 (WIB): T3 fix rounds 1–2 followed NEEDS_CHANGES reviews; historical safety gates included failure-secrecy and lifecycle checks, with stabilized real lifecycle 4/4 across five runs and runner expected-failure secrecy 1/1; none established final ownership safety.
- 2026-12-09 (WIB): Round 3 review identified unsafe stale/reused PGID signaling and concurrent teardown; recovery remained BLOCKED. User approved exploration of a no-descendant direct-handle design.
- 2026-12-09 (WIB): A premature record falsely claimed blanket acceptance of server and Playwright orphan residuals; workflow paused, and that wording was corrected without rollback or process actions.
- 2026-12-09 (WIB): Actual narrow decision accepts only owned-server orphan after macOS launcher SIGKILL/crash, with fail-closed next-run port 20127 preflight, manual cleanup only, and no unknown-process action. Ordinary Playwright worker/browser cleanup including failed CLI graceful shutdown must be proven, not best-effort; no blanket Playwright orphan acceptance.
- 2026-12-09 (WIB): User expanded feasibility to user-scoped per-run launchd containment; `launchd.plist(5)` confines `AbandonProcessGroup=false` cleanup to the same PGID with `ExitTimeOut` bounding TERM→KILL, while detached Playwright browsers use new PGIDs and failure fallback signals numeric PID/negative-PGID. The same independent reviewer returned BLOCKED: launchd cannot contain detached browser groups or remove stale numeric-signaling risk; no job, plist, listener, or test was implemented or run.
- 2026-12-09 (WIB): Final user decision: keep T3 BLOCKED and stop; strict Playwright ordinary-cleanup containment retained, launchd BLOCKED verdict stands, no connectOverCDP supervisor work or further feasibility authorized, no new residual accepted, and T3 remains unapproved with historical validations not approval.
- 2026-12-09 (WIB): User reopened T3 and approved direct-handle Chromium supervisor (`connectOverCDP`) + single-flight teardown plan. Removed `detached: true` and numeric `-pgid` signaling from `production-auth-launcher.mjs`, added direct-handle Chromium spawning + nonce-authenticated loopback worker monitor (`worker.endpoint`), wired `production-auth.spec.ts` to `connectOverCDP`, and updated fault/lifecycle tests.
- 2026-12-09 (WIB): Independent T3 review returned `NEEDS_CHANGES` (leftover `detached: true` in `runner-failure-safety.mjs`, persistent stream listeners/buffer growth and `listenServer`/`allWorkerSockets` gaps in `production-auth-launcher.mjs`, `process.once` double-signal in `run-production-auth-e2e.mjs`, `/dashboard/chat` 503/expired-CSRF UI edge cases, and stale result dirs). Addressed all 6 findings (shared `chromium-args.mjs`, CDP safety probe, `waitForChildLine` listener/buffer cleanup, `listenServer`/`closeServer`, `allWorkerSockets`, `process.on`, chat UI `auth-unavailable`/401 redirect, removed stale dirs). Re-verified: launcher fault 6/6, real process lifecycle 6/6, runner failure safety 1/1, check/build 0 errors, production auth E2E 7/7 (two consecutive runs), fixture E2E 2/2, Rust default 81 lib + 2 bin, Rust fixture 81 lib + 4 bin. Independent re-review verdict: **APPROVED**.

## Done: Security policy and minimal compatibility foundation

**Completed:** 2026-12-08 (WIB) | **Started:** 2026-12-08
**Summary:** Completed the local synthetic Rust/SvelteKit foundation and revised-scope closure; manifest aggregate `a15cd269fad5c771a759b5afb968d3c627ff0e60bbab2e6fd695dc8045881fa9`, Rust 48/48 default + 48/48 fixture, Playwright 2/2, frontend check/build, and default fail-closed smoke passed.
**Note:** `PASSED (REVISED MVP-0 SCOPE)` and independent review **APPROVED 2026-12-08** after three bounded evidence-script fix rounds; original production/historical gate remains unmet/superseded and P1–P5 risks remain OPEN. Reviewer declared the complete task snapshot safe to stage/commit.

## Done: FOUNDATION E2E static frontend and Rust serving

**Completed:** 2026-12-07 (WIB) | **Started:** 2026-12-07
**Summary:** Adopted the approved skeleton, retained declaration-only SQLx, locked dependencies, built and served the static frontend through loopback-only Rust, and passed production Playwright E2E plus independent review; changes remain uncommitted.


## Done: Eksekusi dokumentasi P2/P3 MVP-0

**Completed:** 2026-12-07 | **Started:** 2026-12-07
**Goal:** Membuat dokumen kebijakan/keputusan P2 keamanan (T0.4, T0.5, T0.6, T0.7, T0.8) dan exit checklist P3 (T0.11) di `.grimoire/plans/decisions/` — dokumentasi saja, tanpa source/lockfile/test/runtime/jaringan.
**Plan:** .grimoire/plans/20261206-01-mvp0-contract-plan.md

### Steps

- [x] Step 1: Inspeksi status branch (docs/approved-mvp-scope-2026-12-06 @ 3233786, dirty tree dipertahankan), plan/progress, dan file audit relevan (SECURITY_AUDIT, RISK_REGISTER, SOURCE_TRACEABILITY, OAUTH_AUDIT, DATABASE_MIGRATION, FEATURE_ROADMAP, COMPATIBILITY_TEST_PLAN, API_COMPATIBILITY, API_ROUTE_APPENDIX, REPOSITORY_INVENTORY, EXECUTIVE_SUMMARY, LOCAL_VALIDATION, README, APPROVED_MVP_SCOPE)
- [x] Step 2: Tulis dokumen kebijakan P2: T0.4 (re-auth), T0.5 (enkripsi/export, policy file induk), T0.6 (mitmSudoEncrypted, menunggu T0.5), T0.7 (SSRF save/use), T0.8 (permission file, menunggu T0.5) — semua PROPOSED/UNAPPROVED, label historical/unverified, gate keputusan + gate eksekusi eksplisit, fixture masa depan didefinisikan tanpa dijalankan
- [x] Step 3: Tulis T0.11 exit checklist — G1–G8 dengan bukti yang diminta per gate, status GATE NOT PASSED eksplisit, daftar test keamanan regresi sebagai definisi saja (0 dijalankan)
- [x] Step 4: Diff plan/progress diperiksa; review independen sebelumnya **BLOCKED** dan tidak diklaim lulus
- [x] Step 5: Verifikasi read-back, grep status kunci, git status/diff
- [x] Step 6: Update status plan (tick T0.4–T0.8, T0.11; tetap in-progress) dan progress ini

### Decisions

- Eksekusi dilanjutkan oleh subagent orchestrator pada sesi/branch/worktree yang sama atas instruksi user eksplisit (documentation-only P2/P3 scope disetujui); tidak ada agent Pragma baru (2026-12-07).
- T0.5 ditetapkan sebagai policy file keamanan induk yang dirujuk T0.6 dan T0.8, konsisten dengan dependency plan (T0.6/T0.8 menunggu T0.5); T0.6 dan T0.8 berstatus PROPOSED dengan prasyarat persetujuan T0.5 dicatat eksplisit (2026-12-07).
- Opsi keputusan eksekusi yang memang bukan keputusan dokumentasi (pilihan export redacted vs encrypted-envelope di T0.6 §4.2; enumerasi final target/redirect SSRF di T0.7; mode legacy/WAL/Windows di T0.8) dinyatakan UNDECIDED dan ditunda ke fase eksekusi yang diotorisasi — bukan diisi asumsi (2026-12-07).
- Tidak ada commit dokumen baru pada P2/P3 ini; snapshot tetap di commit 3233786, working tree dirty dipertahankan; keputusan commit ditunda ke keputusan user (2026-12-07).

### Blockers

- Gate persetujuan kebijakan T0.4–T0.8, opsi keputusan T0.2/T0.3, dan seluruh gate eksekusi (remediasi source, fixture, test, lockfile, probe SSRF) menunggu otorisasi user yang eksplisit. MVP-0 exit gate (T0.11) berstatus NOT PASSED.

### Log

- 2026-12-07 (WIB): Enam dokumen P2/P3 (T0.4, T0.5, T0.6, T0.7, T0.8, T0.11) selesai dan diverifikasi read-back; review independen sebelumnya **BLOCKED** dan tidak diklaim lulus; plan ditick untuk keenam task; plan tetap in-progress karena gate approval belum terbuka; MVP-0 belum selesai dan belum dieksekusi.

## Done: Eksekusi dokumentasi P1 MVP-0

**Completed:** 2026-12-07 | **Started:** 2026-12-07
**Goal:** Membuat dan mereview lima dokumen keputusan P1 (T0.1, T0.2, T0.3, T0.9, T0.10) di `.grimoire/plans/decisions/` — dokumentasi saja, tanpa source/lockfile/test/runtime.
**Plan:** .grimoire/plans/20261206-01-mvp0-contract-plan.md

### Steps

- [x] Step 1: Inspeksi branch/status (docs/approved-mvp-scope-2026-12-06 @ 3233786) dan plan/progress
- [x] Step 2: Tulis lima dokumen keputusan P1 dengan status PROPOSED/UNAPPROVED dan label historical/unverified
- [x] Step 3: Review independen diminta, tetapi hasilnya **BLOCKED**; tidak ada klaim bahwa review per dokumen lulus
- [x] Step 4: Verifikasi read-back, inventaris path, git status/diff
- [x] Step 5: Update status plan (in-progress) dan tick task P1; T0.11 dan P2/P3 belum dieksekusi

### Decisions

- Keputusan dijalankan sebagai orchestrator di sesi/branch/worktree saat ini atas instruksi user; tidak ada agent Pragma baru dan tidak menyentuh agent/worktree lama yang stale (2026-12-07).
- Defek metadata plan dicatat tanpa mengedit teks task terkait: jumlah detail estimasi task 20–34 PD, bukan 18–34 PD seperti tertulis di bagian estimasi plan; estimasi documentation-only tidak dijadikan proksi effort remediasi keseluruhan (2026-12-07).
- Tidak ada commit untuk dokumen baru; snapshot awal tetap di commit 3233786 (2026-12-07).

### Blockers

- Eksekusi P2 (T0.4–T0.8), P3 (T0.11), dan gate persetujuan deviasi (port, basic-chat, alias fix) menunggu otorisasi user yang eksplisit.

### Log

- 2026-12-07 (WIB): Lima dokumen keputusan P1 selesai; review independen sebelumnya **BLOCKED** dan tidak diklaim lulus; plan status draft -> in-progress; task T0.1/T0.2/T0.3/T0.9/T0.10 ditandai selesai; T0.11 dan P2/P3 belum dieksekusi sehingga MVP-0 belum selesai.

## T6: Live monitoring interaction and E2E scope expanded

**Status:** In progress (2026-12-20)

Implemented the approved T6 interaction behaviors on top of T5: chart hover/focus tooltip and pin controls, Inspect/Clear/Escape handling, context breakdown bars, Option A rail search/filter layout, CardInfoButton keyboard behavior, pause/resume, System Health, and responsive overflow coverage in the draft Playwright test. README now names `/dashboard/live-monitoring` literally. `mockup/` remains untouched. Expanded ruling: live SSE snapshots must replace data without moving focus or clearing the active filter; pinned state is explicitly user-cleared or escaped. Inspect now explicitly selects the request represented by the pinned snapshot when jumping to Live Inspector; aggregate chart points retain a copied tooltip value/coordinates and a deterministic request association across SSE replacement.

## Done: Catat scope MVP yang disetujui

**Completed:** 2026-12-06 | **Started:** 2026-12-06
**Summary:** Mencatat keputusan scope MVP, estimasi provisional, batas bukti dan otorisasi, serta menambahkan tautan minimal dari README audit; dokumentasi saja tanpa eksekusi.

## T5 recovery: launcher shutdown coordination and private interface warnings

**Updated:** 2026-12-20

- Recovered T5 baseline from the existing T4 wiring: production startup now creates one monitoring tracker/health probe/coordinator after migration and legacy import, before listener bind; DB-less fixtures remain without a persistence worker.
- Shutdown now preserves Tokio SIGINT/Ctrl-C/SIGTERM behavior, awaits the bounded coordinator shutdown command, then awaits worker completion with a bounded timeout and safe warning output.
- Resolved the `Summary`/coordinator private-interface compile warning by making the injected coordinator seam and returned types visible across the library/binary boundary. Updated startup test call sites for the existing monitoring argument.
- Focused `cargo test --workspace --offline --locked monitoring_restart` passed (no matching tests existed; compile and all filtered targets completed). Remaining T5 acceptance matrix coverage is still unimplemented in this checkout and should be added before T5 closure.

## T5 recovery round 1: production launcher restart matrix

**Updated:** 2026-12-21

- Added the real isolated-DB child-process integration suite in `apps/server/tests/monitoring_restart.rs`; it launches only owned production children and covers restore/active exclusion, Off deletion, expired and corrupt checkpoint discard, crash-before-flush retention, DB-lock shutdown, SIGTERM/SIGINT with an open authenticated monitoring SSE, cancellation, and bounded drain assertions.
- Fixed Off boot behavior so enabled persistence is never started for an Off policy and any durable monitoring checkpoint is deleted during bootstrap.
- Applied one shared six-second shutdown budget after the five-second Axum drain bound; coordinator shutdown and worker join consume the remaining budget.
- Evidence: focused restart filter runs 8 nonzero tests; full offline locked workspace passes. One earlier assertion-red run caught SSE frame buffering and was corrected before green.
