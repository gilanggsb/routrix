<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Admin per-API-key token, RPM, and concurrency limits

_Run or resume: read the grimoire `references/plan-execute.md`._

**Goal:** Let admins configure independent token budgets, RPM and concurrency per key without coupling gateway execution to an in-memory backend.
**Branch:** feature/api-key-limits (from development)
**Approach:** Durable SQLite policy and token usage; injected limiter contract with in-memory RPM/concurrency implementation. Rejected: SQLite runtime leases (contention), Redis now (unneeded service/dependency).
**Approval:** User approved implementation/defaults, swappable limiter abstraction, and continued T3 supervisor repair beyond prior retry limit. User requested a WIP checkpoint commit, completed as f07ec51900440b42754b2876c07e9ff8dec53de8. Continue T3–T6 with new production-path regression evidence. No new dependency, additional commit, merge or push is approved.
**Assumptions:** Single application process; UTC calendar boundaries; soft token cap based on committed reported input+output usage; retained history counts toward quotas; missing/pruned history cannot substantiate lifetime totals. Request attribution uses admission time. No usage reset on policy update.
**Out of scope:** Redis implementation, multi-instance guarantees, hard token reservations, manual reset, usage charts, new dependencies, non-inference endpoint limiting, unrelated refactors.
**Security:** Unauthorized policy modification (T1/T5 auth+CSRF tests); quota bypass/cross-key interference (T2/T3/T4 isolation and race tests); leaked concurrency resources or secrets (T3 cancellation tests, metadata-only responses).
**Created:** 2026-12-13 06:57 WIB
**Updated:** 2026-12-14 16:26 WIB

## Tasks

### [x] T1. Durable policy and admin API
- Waits on: none
- Files: apps/server/src/shared/db_core/{migrations,mod,models}.rs; features/keys/{repo,handlers}.rs; features/settings/{export_repo,import_repo}.rs; shared/db_core/legacy_import.rs; associated db_tests and api_tests (edit/split focused modules as needed).
- Interface: metadata fields dailyTokenLimit, monthlyTokenLimit, lifetimeTokenLimit, rpmLimit, concurrentLimit are null or positive integers <= JS safe integer/SQLite bound. PUT omitted = unchanged, null = unlimited. Existing/legacy keys default unlimited. Runtime lookup and metadata agree; never expose key material in policy metadata.
- Test: schema upgrade/reopen preserves existing keys and usage; null/omitted/positive round-trip; invalid zero/negative/fraction/overflow/string rejected; authenticated admin+CSRF required; API-key bearer cannot mutate; settings export/import preserves limits and legacy defaults.
- Edge cases: mixed invalid update is atomic; updating limits preserves model access/name/active state; delete/import/restart do not leave incompatible policy data.
- Verify: targeted migration/policy/API tests then cargo test --workspace --offline --locked -> pass.

### [x] T2. Backend-independent admission and in-memory implementation
- Waits on: T1
- Files: apps/server/src/features/keys/limiter/ (new focused modules); shared/http/state.rs and module wiring; limiter tests.
- Interface: injected async-compatible limiter contract admits internal key ID + current policy/time atomically for rolling 60s RPM and active concurrency, returning an owned permit/lease or typed local rejection. Gateway must not depend on concrete memory state. Release supports explicit async completion plus cancellation-safe fallback; do not assume remote release can await in Drop. Backend outage has explicit failure, not silent bypass.
- Test: fake-clock exact rolling boundary, two keys isolated, atomic parallel admission, admitted calls count once, denied admissions do not consume RPM, policy changes do not reset active state, permit release is idempotent, stale inactive state can be bounded/evicted safely.
- Edge cases: null constraints unlimited; changing policy below active usage rejects new work without interrupting existing requests; restart resets runtime counters, documented single-process contract. No registry or Redis dependency.
- Verify: deterministic limiter unit tests and cargo check --workspace --tests --offline --locked -> pass.

### [x] T3. Gateway admission and streaming permit lifecycle (revised: request supervisor)
- Revision approval: User explicitly approved request-supervisor redesign and fix round 4 after original three rounds left a pre-header ownership defect. This is a revised task, not silent continuation of the failed approach. No new dependency is approved.
- Revised approach: Start one request supervisor task before awaiting upstream headers. Supervisor owns admission permit and upstream operation from inception, delivers response/body through a channel, observes caller/body cancellation, and waits for actual upstream connection/task termination acknowledgement before explicitly releasing the permit. Both JSON and SSE follow this lifecycle. Cleanup helpers must be wired into active execution; unused speculative cleanup code is removed. Never release a permit while an owned connection task is still terminating.
- Revised regression requirements: Deterministic concurrent=1 integration tests must hold termination acknowledgement pending after pre-header cancellation/handshake timeout/send error and demonstrate local 429/no re-admission, then permit re-admission only after acknowledgement. Prove JSON and queued SSE body retention through EOF/drop, cancellation during release, upstream error/fallback cleanup, aliases and keyed dashboard shared bucket, retries charged once, concurrent rejection without invented Retry-After. Use synchronization barriers rather than timing-only sleeps; verify tests exercise the active production path. Independent review must trace pre-header ownership, not just passing tests.
- Waits on: T2
- Files: apps/server/src/features/gateway/{executor,executor_io,streaming,handlers}.rs; api_tests/gateway_* tests; any small dedicated body-lifecycle module required.
- Interface: one admission after authentication/validation and candidate resolution, before fallback loop. Chat/Messages/Responses/Compact, aliases and keyed dashboard share internal key bucket; unkeyed admin dashboard preserves behavior. Exclude root/count_tokens/web-fetch. Typed local limit errors -> 429 with stable reason codes; Retry-After when predictable, distinct from upstream errors.
- Test: local reject dispatches no upstream request; alias buckets shared; provider retries consume one admission; JSON errors/success release; stream remains active after headers and queued frames until downstream EOF/drop and upstream cleanup.
- Edge cases: disconnect, cancellation, upstream failure, timeout and early body drop release exactly once without leaking or prematurely freeing slot; no transaction held across provider execution/stream.
- Verify: focused gateway/SSE integration tests with controlled local fixtures -> pass; no real provider credentials.

### [x] T4. Durable soft token quota checks
- Waits on: T3
- Files: apps/server/src/features/keys/ quota modules (new); features/usage/repo.rs; shared/db_core migrations/index if needed; gateway accounting integration; db_tests/policy_usage_tests.rs and gateway quota tests.
- Interface: before admission dispatch, reject if committed prompt+completion sum reaches any enabled daily/monthly/lifetime cap. Query by internal key ID using appropriate index/durable aggregate; UTC daily/monthly boundaries and admission-time attribution. Existing history counts where available. Usage persistence failures are explicit; do not silently claim enforcement when accounting fails. Preserve existing retention/export semantics and document their quota limitations.
- Test: independent caps and unlimited, exact boundaries, daily/monthly rollover and lifetime non-reset, request spanning midnight attributed to admission, JSON/SSE reported usage, missing usage limitation, key isolation, restart, policy update preserves consumption, concurrent requests demonstrate documented soft-cap overshoot.
- Edge cases: no hard-cap guarantee; count selected-response reported usage, not speculative billed costs of every fallback attempt; persistence failure surfaced without exposing upstream secrets. Avoid N+1/hot-path full history scans.
- Verify: quota/database/gateway tests then default and e2e-fixture Rust suites -> pass.

### [x] T5. Admin limits modal and clear usage summary
- Waits on: T4
- Files: frontend/web/src/lib/api-client.ts; features/keys/{services/keys-api.ts,logic/keys.ts,logic/keys-pure.ts,ui/KeysPage.svelte,ui/ApiKeyRow.svelte}; new limits logic/modal and paired CSS; frontend/web/tests/{feature-logic.test.ts,dashboard-management.spec.ts} or focused tests.
- Interface: per-row Limits action opens modal with five independent explicit Unlimited toggles and validated numeric inputs. Partial save updates limits only; cancel discards draft; errors retain draft; loading/busy states prevent duplicate save. Show concise committed token usage/limits, UTC reset and soft-cap wording; no claim of live runtime telemetry.
- Test: form init/unlimited/positive/invalid, partial payload does not clobber access; modal opening/cancel/save/reload and failure state; auth/CSRF behavior unchanged; accessible labels/focus and existing ModalDialog conventions.
- Edge cases: numeric safe range and no blank-to-zero conversion; policy changed while modal open does not overwrite unrelated metadata; existing keys appear unlimited.
- Verify: npm --prefix frontend/web run test:unit; npm --prefix frontend/web run check; npm --prefix frontend/web run build; npm --prefix frontend/web run test:e2e:dashboard -> pass.

### [x] T6. Integration verification, documentation and review
- Waits on: T5
- Files: relevant existing deployment/feature documentation; this plan and .grimoire/progress.md; scoped fixes from review only.
- Interface: document single-process/restart contract, future shared backend lease/expiry needs, rolling RPM, UTC windows, soft-cap and missing/pruned usage limitations, excluded endpoints. No secrets in docs/test output.
- Test: automated checks before independent review; address findings within approved scope; re-run affected checks after final code edit. Separate test execution, compile-only results and untested scenarios in final report.
- Edge cases: if command denied stop and report, never bypass; new dependency or changed behavior outside approval requires escalation; do not mark unrun checks as passed.
- Verify: cargo fmt --check; cargo check --workspace --tests --offline --locked; cargo check --workspace --tests --features server/e2e-fixture --offline --locked; cargo test --workspace --offline --locked; cargo test --workspace --features server/e2e-fixture --offline --locked; frontend check/build/unit and relevant E2E suites. Final git diff/status -> scoped, no commit/merge/push.

## Review focus
- Swappable backend contract must accommodate remote atomic admission and async lease release without tying gateway to a concrete backend (T2/T3).
- Concurrent ownership must include downstream SSE lifecycle and upstream cancellation cleanup (T3).
- Nullable/partial policy compatibility and authorization (T1/T5).
- Honest soft-cap accounting, boundary attribution, durable history and errors (T4).
