<!-- plan
status: done
phase: 1 of 1
-->
# Plan: NER idle memory

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`. `Read first` paths are in that skill._

**Goal:** With NER on, RAM drops from ~600 MB to <= ~80 MB soon after scans stop, because most installs scan in short bursts and hold an idle model the rest of the day.
**Branch:** perf/ner-idle-memory (from development)
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** idle timeout as a policy setting (list of values, live at next tick) plus `malloc_trim` after unload and after a burst - admins pick their RAM/latency trade-off without a restart. Rejected: only lower the const (no choice for busy installs); env var (needs restart, not visible in the UI).
**Assumptions:** Ruling: T2 reads the idle timeout from the stored policy every 30 s tick (None on read failure keeps the model); null idleUnloadMinutes rejected per spec - cheap read, cost if wrong: one DB read per tick (2026-12-26); default 5 min, options 1, 3, 5, 15, 30, 60 (missing field = 5); idle tick 60 s -> 30 s; cold-load hash stays (integrity over speed); all CODER native (agy/opencode often fail here); measurements in Docker linux/glibc, 4 cores, MALLOC_ARENA_MAX=2.
**Out of scope:** concurrency limit 2 -> 1; vocab-trimmed model; skipping the SHA-256 pass on reload.
**Security:** none: no auth, token, or trust-boundary path changes; the new field goes through the existing admin-only PATCH /api/settings validation (bad values rejected in T2).
**Created:** 2026-12-26 06:26 (WIB)
**Updated:** 2026-12-26 09:40 (WIB)

Facts (Explore, 2026-12-26): `NER_IDLE_UNLOAD` const 15 min (`privacy/ner/runtime.rs:29`), tick 60 s
(`ner/idle.rs:14`), unload `Slot::unload_idle` (runtime.rs:86-99, in-flight keeps it via `Arc::strong_count`),
cold load re-hashes 3 files (runtime.rs:156-158, 206-216). NER config `{enabled, thresholds}`
(`ner/config.rs:53-57`, parse :86-110). List-setting pattern: pricing interval (`usage/catalog_sync.rs:29-30, 64-81`).
VPS today: ~600 MB loaded idle, 1,018 MB peak (20 parallel), 658 MB 20 s after.

## Tasks

### [x] T1. Baseline numbers

- Loaded: none; skills: none

Result (Docker linux/glibc, 4 cores, MALLOC_ARENA_MAX=2, development cc69ce8; scan = blocked dashboard
chat with a fake name and address, ~2 KB):

| State | RSS |
|---|---|
| Boot | 14 MB |
| Loaded, idle 10 s | 443 MB |
| 10-parallel burst peak (max 7.2 s) | 795 MB |
| 20 s after the burst | 489 MB |
| After the 15 min unload (1000 s idle) | 245 MB |
| After one cold scan | 667 MB |

Warm scan 711 ms; first scan after unload 1,772 ms, so a cold load (hash + session) costs ~1.06 s. The unload
frees the session but glibc keeps ~230 MB of heap: the trim in T2 targets that.

- Waits on: none
- Read first: none: measurement only, no code change
- Files: this plan (edit)
- Interface: none
- Test: none: numbers only
- Edge cases: macOS RSS compresses idle pages: measure in Docker only
- Verify: table in this file with RSS loaded+idle, after a 10-parallel burst (+20 s), after the 15 min unload, and cold-load ms of the first scan after unload -> all four filled

### [x] T2. Idle timeout setting and trim after unload (server)

- Loaded: references/code-rules.md (coder); skills: none

- Waits on: T1
- Read first: references/code-rules.md
- Files: `privacy/ner/config.rs`, `privacy/ner/runtime.rs`, `privacy/ner/idle.rs`, policy parse/to_value if needed (edit); `ner/tests/idle_tests.rs`, config tests (edit)
- Interface: `privacyFirewall.ner.idleUnloadMinutes: u32` in {1,3,5,15,30,60}, default 5, echoed by GET settings; `Slot::unload_idle(now, timeout: Duration) -> bool`; the tick reads the timeout from the live policy; after a true unload it calls `release_free_memory_blocking()` in the same blocking task
- Test: `idle_minutes_default_is_five`: missing field -> 5; `idle_minutes_rejects_unlisted`: 2, 0, 61, "5", null -> invalid input; `unloads_after_configured_minutes`: fake clock, 3 min set -> loaded at 2:59, unloaded at 3:00; `policy_change_applies_next_tick`: 15 -> 1 min unloads on the next tick; existing in-flight and version-swap tests still pass
- Edge cases: old stored settings without the field: load as 5; policy read fails at tick: keep the model, retry next tick; NER disabled mid-idle: existing clear path unchanged
- Verify: `cargo test -p server ner` -> all pass; `cargo clippy --workspace --all-targets -- -D warnings` -> clean

### [x] T3. Trim once after a burst

- Loaded: references/code-rules.md (coder); skills: none

- Waits on: T2
- Read first: references/code-rules.md
- Files: `privacy/inference_gate.rs` or `privacy/pipeline.rs` (edit), their tests
- Interface: when the last in-flight NER scan finishes (gate back to full), call `release_free_memory_blocking()` once on a blocking thread; never while another scan runs
- Test: `trim_fires_once_when_gate_returns_full`: injected counter = 1 after 3 overlapping scans end; `no_trim_while_scan_runs`: counter = 0 while one permit is held
- Edge cases: scan panics or times out: permit still drops and the transition still counts once; preview permit (`handlers.rs:97-99`) counts as in-flight
- Verify: `cargo test -p server privacy` -> all pass

### [x] T4. UI select and copy

- Loaded: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md (coder); skills: none

- Waits on: T2
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: `frontend/web/src/features/privacy/ui/NerSection.svelte`, `features/settings/logic/privacy-ner-config.ts`, `features/privacy/logic/ner-format.ts`, their tests (edit)
- Interface: select "Free RAM after idle" with the six options, saved through the existing NER PATCH; copy "Freed after N minutes idle" uses the set value (ner-format.ts:46)
- Test: config parse: missing -> 5, unknown -> 5; format: 1 -> "1 minute", 15 -> "15 minutes"; save sends `idleUnloadMinutes`
- Edge cases: server lacks the field (older build): show 5, save still works
- Verify: `make test-unit` and `make check` -> pass; DESIGN.md select style followed

### [x] T5. Measure and docs

- Loaded: none; skills: none

Result (same script as T1, image from T3 commit, default 5 min; waited 380 s):

| State | Before (T1) | After |
|---|---|---|
| Loaded, idle 10 s | 443 MB | 431 MB |
| 10-parallel burst peak | 795 MB | 764 MB |
| 20 s after the burst | 489 MB | 460 MB |
| After the idle unload | 245 MB (15 min) | 61 MB (5 min) |
| After one cold scan | 667 MB | 491 MB |
| Warm / first scan after unload | 711 / 1,772 ms | 742 / 1,912 ms |

Target met (<= ~80 MB after unload). The burst trim saves only ~30 MB: the model and ORT arena stay loaded.
Checks: `make test-rust` 2059 passed, 0 failed; clippy and fmt clean; `make test-unit` and `make check` pass;
Playwright `privacy-ner.spec.ts` 5 passed; Docker build ok.

- Waits on: T3, T4
- Read first: none: docs and numbers only
- Files: this plan, `docs/ner.md` (:104, :118-121, :152), `docs/privacy-firewall.md:557`, `crates/ner-engine/README.md:87` (edit)
- Interface: none
- Test: none: re-run the T1 script on the new image
- Edge cases: cold load > NER budget: report it, do not hide it
- Verify: before/after table here and in docs/ner.md; `make test-rust` -> 0 failed; Docker build ok

### [x] T6. Trim after Remove (added 2026-12-26 after user report)

- Waits on: T2
- Read first: references/code-rules.md
- Loaded: references/code-rules.md (earlier); skills: none
- Files: `privacy/ner/runtime.rs`, `privacy/ner/mod.rs`, `shared/alloc.rs`, `ner/tests/idle_tests.rs` (edit)
- Interface: `Slot::clear() -> bool` (true when a model was in the slot); Remove and the "files gone" path call `release_free_memory_soon()` (spawn_blocking when a runtime exists)
- Test: `clear_reports_a_loaded_model_and_frees_it`: empty -> false; loaded -> true and engine dropped; second clear -> false
- Why: VPS after Remove held 365 MB RSS (335 MB anonymous) because Remove emptied the slot without a trim, and the idle tick then had nothing to unload.
- Result (Docker): after Remove, base 366 MB at 5 s (49 MB at 45 s here; the VPS stayed at 365 MB), T6 73 MB at 5 s.
- Verify: `cargo test -p server --lib ner` -> 106 passed; clippy clean

## Review focus

- Unload while a scan holds the engine (must keep it): covered by T2 existing in-flight test
- Trim storm under steady traffic (trim only on the full-gate transition): covered by T3
- Old settings or older web build without the field: covered by T2 and T4 edge cases
