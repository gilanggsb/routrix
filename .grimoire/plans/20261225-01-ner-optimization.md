# NER RAM and latency optimization

Status: done 2026-12-25 (decisions: vendor orp, limit 2, fail_open forwards regex-protected body, idle unload 15 min, balanced profile)
Date: 2026-12-25
Branch: `feat/privacy-firewall-phase5` (PR #39, NER is not released yet)

## Why

Stress test on the dev server (debug build, macOS arm64, model ready, person/address set to block for the test):

| Case | RSS |
|---|---|
| Idle, model not loaded | 32 MB |
| Model loaded | 760–820 MB |
| 10 parallel requests (5 KB) | peak 2.6 GB |
| 20 parallel requests (3 KB) | peak 2.5 GB |
| 30 s after the burst | 1.37 GB |

Latency about 350 ms per KB (debug). A message of 30 KB or more fails with `500 privacy_internal_error`
after about 10 s. The Test text tab never runs NER. gila-vps has 2.8 GB free.

## Causes (Explore + swarm, 2026-12-25)

Memory:
- No concurrency limit: one `spawn_blocking` per request (`privacy/pipeline.rs:50`); every request runs
  `session.run` at once on one shared session (`run(&self)` is `Sync` for CPU), so all activations live together.
- The ORT CPU arena is on (orp registers no EP, `orp model.rs:19-24`) and never shrinks in normal use; peak stays
  until the session is dropped. ORT's only release path is the run option `memory.enable_memory_arena_shrinkage`.
- Memory pattern is on; gline pads each batch to its longest prompt (`gline encoded.rs:64,70-77`), so shapes vary
  per call and each shape adds a plan.
- Prepacking keeps a second copy of quantized weights; other projects cut 0.9–1.1 GB at load by disabling it
  (memcan #44, sherpa-onnx #4557). Likely part of our 800 MB floor.
- orp builds the session itself (only threads, EPs, Level3) and calls `run` without `RunOptions`; gline-rs pins
  `orp 1.0.0` and `ort =2.0.0-rc.9`. Prepacking, memory pattern and arena shrink need a patched orp.
  Env-level knobs without a patch: `ort::init().with_execution_providers(..)` and `with_global_thread_pool(..)`.

Correctness and safety:
- Budget 10 s per text field, not per request; it starts before `engine()`, so a cold load counts
  (`ner/detector.rs:30,83,88,95`). A failed load is cached for 30 s (`ner/runtime.rs:27,59`).
- A NER failure makes the whole scan return zero findings (`pipeline.rs:95-101`, `report.rs:115-135`); with
  `fail_open` the original body, credentials included, can go out unchecked.
- Per-key overrides and `ruleActions` (`ner-person`, `ner-address`, `ner-address-cue`) can raise NER actions above
  the global category (`key_override.rs:78-103`, `rule_controls.rs:109-130`, `policy/mod.rs:187-200`).
- Guard rescan reruns NER on redacted fields (`guard.rs:233-245`); it is the only check for name leftovers when a
  NER rule redacts (`guard.rs:8`). Unchanged fields already hit the cache.
- `Finding` needs a category (`types.rs:106-112`); rollup drops keys without `:` (`rollup.rs:67-71`).
- Preview uses sync `scan_text` (skips NER) and the unsaved-rules branch has no detector (`handlers.rs:61,150-153`).
- NER on without an installed model silently gives address cues only (`rules.rs:98-101`).

## Targets

- 20 parallel requests: peak RSS ≤ about 1.2 GB.
- 60 s after a burst: RSS ≤ model floor + about 150 MB.
- Model floor: lower than 800 MB if prepacking off proves safe for latency.
- Release build: a 100 KB message with NER rules on `log_only` never returns 500.
- Single-request latency in release not worse than + 15 %.
- No case where a NER failure lets regex-detected data (credentials, email, card...) through unchecked.

## Tasks (all CODER: native)

### [x] O1. Benchmark harness and baseline
- Goal: repeatable RAM and latency numbers in release, to choose O3 settings and verify everything.
- Files: `crates/ner-engine/examples/ner_bench.rs`, `crates/ner-engine/README.md`.
- How: loads the installed model from a data dir; sizes 1/5/20/100 KB, concurrency 1/2/4/10/20 (bench-side
  semaphore option), same text generator as the stress test; prints p50/p95 latency, peak RSS, RSS after 60 s.
  Not part of `make test-rust`.
- Acceptance: baseline table in this plan before O2/O3.

**Baseline (release, macOS arm64)** — Mac, 8 cores, arm64, 2026-12-25, engine as is (4 threads, batch 8
chunks, no memory options). One invocation per row:

```sh
cargo build --release -p ner-engine --example ner_bench
target/release/examples/ner_bench --data-dir .routrix/data/ner/files \
  --concurrency <C> --sizes <KB> --requests <N> --idle-secs <0|60>
```

RSS before load 2 MB; after load and one warm-up request 789 MB.

| concurrency | size | requests | p50 | p95 | peak RSS | RSS after idle |
|---|---|---|---|---|---|---|
| 1 | 5 KB | 40 | 1484 ms | 1917 ms | 1291 MB | - |
| 2 | 5 KB | 40 | 2466 ms | 2732 ms | 1760 MB | - |
| 4 | 5 KB | 40 | 4720 ms | 5184 ms | 2373 MB | - |
| 10 | 5 KB | 40 | 11945 ms | 13218 ms | 3775 MB | - |
| 20 | 5 KB | 40 | 28407 ms | 32769 ms | 3745 MB | 12 MB (60 s idle) |
| 1 | 1 KB | 20 | 391 ms | 595 ms | 874 MB | - |
| 1 | 20 KB | 10 | 5469 ms | 6739 ms | 1399 MB | - |
| 1 | 100 KB | 4 | 36185 ms | 47817 ms | 1384 MB | - |

Notes: peak RSS is sampled every 50 ms with `ps`, so it varies by a few hundred MB between runs. The
"after idle" 12 MB is not the real floor: macOS compresses idle pages of the process, so `ps` RSS drops
while the model is still loaded. Use the 789 MB "after load" figure as the floor on this machine.
The `--threads` flag is not implemented: `gliner.rs` fixes `THREADS = 4` (O2/O3 will expose it).

### [x] O2. Patched orp session options
- Goal: control ORT memory options that orp hides.
- Files: `vendor/orp/` (copy of orp 1.0.0 with its license), root `Cargo.toml` `[patch.crates-io] orp`,
  `crates/ner-engine/src/gliner.rs`, `deny.toml` if needed, `docs/privacy-firewall.md` (upgrade notes).
- How: add optional fields to orp `RuntimeParameters` (prepacking, memory pattern, arena shrink per run via
  `RunOptions`), applied in `Model::new` / `Model::run`. gline passes `RuntimeParameters` through unchanged.
  Keep the diff to orp small and listed in `vendor/orp/PATCHES.md`.
- Acceptance: builds on CI targets; behavior unchanged with defaults; `cargo deny` passes.

### [x] O3. Choose memory settings with O1
- Goal: pick the smallest-RAM settings within the latency target.
- Files: `crates/ner-engine/src/gliner.rs`, `ner/detector.rs` (batch), README.
- Balanced profile (default goal: RAM and latency both stay good):
  - Wins on both sides: token-budget batches with chunks sorted by length (less padding); memory pattern off;
    intra threads = available cores / concurrency limit (min 1, max 4).
  - Small latency cost, always on if O1 agrees: arena shrink per run (about 3 %).
  - Only if O1 shows < 15 % latency loss: prepacking off.
  - Arena off: not used unless all of the above miss the RAM target.
- Variants measured with O1: each item above alone and combined; batch token budget values.
- Acceptance: variant table in this plan; chosen values documented with the numbers; single-request release
  latency within + 15 % of baseline.

**Results (release, macOS arm64, 8 cores, 2026-12-25)**

| variant | c1 5 KB p50 / p95 | c2 5 KB p50 | c1 20 KB p50 | peak RSS c1 5 KB (footprint) | peak RSS c2 5 KB | after load |
|---|---|---|---|---|---|---|
| baseline (fixed 8, 4 threads) | 1328 / 1987 ms | 2378 ms | 5180 ms | 1190 (1054) MB | 1368 MB | 780 MB |
| budget 480 | 1267 / 1446 ms | 2308 ms | 4952 ms | 1342 (1190) MB | 1349 MB | 778 MB |
| budget 240 | 1166 / 1330 ms | 2306 ms | 4740 ms | 882 (728) MB | 1012 MB | 680 MB |
| budget 960 | 1420 / 1570 ms | 2622 ms | 5450 ms | 1332 (1179) MB | 1928 MB | 1072 MB |
| memory pattern off | 1335 / 1444 ms | 2446 ms | 5244 ms | 822 (668) MB | 1022 MB | 772 MB |
| prepacking off | 1600 / 2178 ms | 2652 ms | 5740 ms | 1146 (1000) MB | 1229 MB | 754 MB |
| arena shrink | 1304 / 1425 ms | 2362 ms | 5195 ms | 1252 (1099) MB | 1710 MB | 758 MB |
| 2 threads | 1572 / 1704 ms | 2766 ms | 6204 ms | 1234 (1080) MB | 1338 MB | 784 MB |
| **balanced** (budget 480 + mem pattern off + arena shrink) | 1242 / 1434 ms | 2297 ms | 4814 ms | 813 (660) MB | 1203 MB | 848 MB |
| balanced + prepacking off | 1362 / 1494 ms | 2499 ms | 5365 ms | 1002 (836) MB | 1174 MB | 894 MB |

Median of 2 runs per row (10 requests each; c1 = concurrency 1, c2 = concurrency 2). Peak RSS is sampled
every 50 ms and varies by a few hundred MB between runs, so differences under about 300 MB are noise. "Footprint"
is macOS `phys_footprint` (counts compressed pages, closer to Activity Monitor). 60 s idle of the balanced
profile at c2: peak 1174 MB, still 1174 MB after idle (footprint 1023 MB); no unload yet (O6), and no
compression drop in this run.

**Chosen (balanced profile)**
- Token-budget batches: chunks sorted longest first, one engine call holds at most 480 padded words
  (`BATCH_WORD_BUDGET`, same size as the old 8 full chunks). Budget 240 looked better on RAM and latency but
  was measured alone and is within noise of 480; 960 was clearly worse. Revisit 240 with O7.
- Memory pattern off: no latency cost, lowest peak RSS in the table.
- Arena shrink per run: on (latency within noise, about 0 %).
- Prepacking stays on: off costs +20 % p50 at c1 (1600 vs 1328 ms), over the 15 % rule, and it did not lower
  the after-load RSS here (754 vs 780 MB).
- Arena off: not used (balanced after-load RSS is 848 MB, but peak at c1 5 KB is 813 MB; the target is met
  without it).
- Intra threads: `available_parallelism / NER_CONCURRENCY_LIMIT (2)`, clamped 1..=4 (4 on this 8-core Mac).
  2 threads was 18 to 20 % slower at c1.
- Single-request latency vs baseline: c1 5 KB 1242 vs 1328 ms (-6 %), c1 20 KB 4814 vs 5180 ms (-7 %). Within +15 %.

### [x] O4. Concurrency limit and per-request deadline
- Goal: bounded parallel inference; one deadline per request; cold load outside it.
- Files: `privacy/pipeline.rs`, `privacy/scan.rs`, `privacy/detector.rs` (deadline param), `ner/detector.rs`,
  `ner/runtime.rs`, `privacy/guard.rs`, tests.
- How: global `tokio::sync::Semaphore` (2 permits, constant). `acquire_owned` once per request in
  `evaluate_request` before `spawn_blocking`, only when `runs_inference()`; the permit moves into the closure
  (guard and shadow passes inside never acquire again). Permit wait has its own cap (30 s; hitting it is a guard
  failure). One inference deadline per request (10 s), threaded through all fields and the rescan. Model load runs
  before the deadline starts. Guard rescan runs NER only when a NER rule resolves to `redact` for this request;
  otherwise regex only. Unchanged fields keep using the cache.
- Acceptance: stub-engine tests: never more than N concurrent infers; deadline shared across fields; load not
  counted; wait cap; rescan calls the engine only in the redact case; no permit leak on panic.

### [x] O5. Safe failure: regex fallback and best effort
- Goal: a NER failure never removes regex protection, and never breaks log-only users.
- Files: `privacy/pipeline.rs`, `privacy/scan.rs`, `privacy/rules.rs`, `privacy/report.rs`, request detail types,
  frontend request detail (small badge), tests, docs.
- How:
  - On NER timeout or error, rescan the same text without the model (regex detectors and address cues) and use
    that result. Never cache a partial or fallback result.
  - Best effort: when every NER rule id resolves (effective per-request policy: key override + `ruleActions` +
    category) to `log_only` or off, keep fallback findings plus NER hits found so far and continue. Mark the
    request `nerPartial: true` (report field, not a Finding) and count it daily.
  - Strict: when a NER rule resolves to `redact` or `block`, follow `onGuardFailure` as today, but with
    `fail_open` forward the regex-protected body, not the original.
- Acceptance: tests for best effort (per-key override and ruleActions cases), strict fail_closed, strict fail_open
  forwards the regex-protected body, partial never cached, credentials still blocked when NER fails; docs updated.

### [x] O6. Idle unload
- Goal: free model RAM when NER is idle.
- Files: `privacy/ner/runtime.rs`, tests.
- How: drop the engine after 15 minutes without an infer and with no in-flight `Arc`. Check on a background tick;
  never take the slot lock on an async worker. Drop the old engine before loading a new version (no two models).
  A load failure after an unload does not reject requests: O4 keeps load outside the deadline and O5 falls back.
- Acceptance: fake-clock tests (unload, in-flight keeps it, version swap keeps one model); O1 shows RSS near idle.

### [x] O7. Test text runs NER
- Goal: the preview matches the gateway.
- Files: `privacy/handlers.rs`, a helper next to `scan_preview`, api tests, Test text UI (busy/error state).
- How: when the rule set runs inference, `try_acquire` the shared semaphore (busy → "NER busy, try again"),
  scan in `spawn_blocking` via `try_scan_text`; the unsaved-rules branch attaches the detector. A detector
  failure shows an error, never "no findings".
- Acceptance: api tests with the stub engine: person finding in preview, busy reply, failure message.

### [x] O8. Dev speed, status and copy
- Goal: usable dev build and honest UI numbers.
- Files: root `Cargo.toml` (`[profile.dev.package.*]` opt-level 3 for `tokenizers`, `gline-rs`, `orp`, `ndarray`),
  `ner-format.ts`, `NerConfirmDialog.svelte`, NER section status line, `docs/privacy-firewall.md`.
- How: dialog shows measured numbers from O1 ("while loaded", peak under load, unloads when idle) and notes that
  Recommended keeps person/address on log only. Show "model not installed" next to the toggle when NER is on
  without a model.
- Acceptance: debug-build latency improves (record); frontend check/unit pass.

**Result (debug, macOS arm64, 2026-12-25)** — `cargo run -p ner-engine --example ner_bench -- --data-dir
.routrix/data/ner/files --concurrency 1 --sizes 5 --requests 4 --idle-secs 0`:

| profile | p50 | p95 | peak RSS |
|---|---|---|---|
| before (no package opt-level) | 1276 ms | 1413 ms | 1177 MB |
| after (`opt-level = 3` for tokenizers, gline-rs, orp, ndarray) | 1312 ms | 1507 ms | 1246 MB |

No measurable gain: inference runs in the native ONNX Runtime, which is already optimized. The profile cost a
one-time rebuild of about 45 s, so it was **not kept** (Cargo.toml unchanged). Dialog copy, the "Model not
installed — only address cues run" status, and the docs now use the measured numbers (0.8 GB loaded, 1.2 GB
under load, 15 min idle unload, about 1 to 1.5 s per 5 KB).

## Verify (after O8)

`make test-rust`, clippy `-D warnings`, `cargo fmt --check`, `cargo deny check`, frontend check/unit/build,
Playwright privacy specs (port 20193), O1 bench in release (before/after table), Docker image build, and the
Ardia stress test again.

## Decisions (owner, 2026-12-25)

1. Vendor a patched orp in `vendor/orp`.
2. Concurrency limit 2.
3. Strict `fail_open` forwards the regex-protected body, not the original.
4. Idle unload after 15 minutes.
5. Balanced profile (O3) as the default.

## Estimates before O1 (not measured)

Floor about 800 MB (450–600 MB only if prepacking off passes), 20-parallel peak about 0.7–1 GB, back near the
floor after a burst, about 100 MB after idle unload, 30 KB+ messages no longer 500.

## Verify results (2026-12-25)

- `make test-rust` 2027 passed, 0 failed; clippy `-D warnings`, fmt, `cargo deny` clean.
- Frontend check 0 errors, unit pass, build ok; Playwright 77/77 (port 20193, release server).
- Bench, release, balanced profile, 20 requests of 5 KB through the limit of 2 (models a 20-request burst):
  peak RSS 1294 MB (footprint 1140 MB), p50 3381 ms; RSS 60 s after 1051 MB (arena shrink did not lower RSS on
  macOS; idle unload frees it after 15 min). Baseline at 20 parallel: peak 3745 MB, p50 28407 ms.
- Docker image build: ok.
- Server-level stress rerun (release server on a separate port with a fresh DB, test login, copied model, a dummy
  provider; every request blocked locally; the user's dev server untouched; done with curl because the browser
  session belongs to the dev server):
  - serial 2/5/10/30 KB: 431/1329/2464/7282 ms, all `privacy_blocked`; 50 and 100 KB: about 10.5 s, `privacy_blocked`
    via the regex fallback (before: 500 `privacy_internal_error` from 30 KB).
  - 10 parallel × 5 KB: peak 1183 MB, wall 12.0 s (before: 2.6 GB, debug build).
  - 20 parallel × 3 KB: peak 1186 MB, wall 13.6 s (before: 2.5 GB).
  - RSS 30 s after: 617 MB; 60 s after: 570 MB (before: 1.37 GB at 30 s).

## Follow-up experiments (2026-12-25, not adopted)

Release bench, 1 scan of 5 KB, balanced profile. Instrumentation was temporary and reverted.

| Variant | p50 c1 | Footprint after load / after warm-up | Peak c1 / c2 | ID address F1 |
|---|---|---|---|---|
| current (embedded weights, opt Level3) | 1290 ms | 424 / 608 MB | 815 / 1230–1354 MB | 0.75 |
| external weights, Level3 | 1318 ms | 243 / 593 MB | 791 / 1051–1139 MB | 0.75 (golden identical) |
| external weights, Level1 | 1382 ms | 243 / 579 MB | 810 / 1010 MB | 0.72 |
| external weights, opt off | 1501 ms | 222 / 484 MB | 625 / 839–949 MB | 0.67 (golden FAIL; ID person 0.86) |

- Graph optimization level: keep Level3. Lower levels cost 7–16% latency and lose accuracy (the model baseline was
  measured at Level3; fusions change int8 numerics).
- External weights: saves ~180 MB right after load, but after the first scan the gap is ~12 MB, because inference
  reuses memory freed by the load. c2 peak may drop 100–200 MB (noisy). Cost: convert the model (ONNX protobuf in
  Rust, or a self-hosted mirror with a new hash in the manifest). Revisit only if a small VPS still runs out of RAM.
- Remaining RAM is ORT holding about 2x the weights (364 MB live for 197 MB of weights) plus DeBERTa attention
  activations; idle unload and the limit of 2 cover it.
