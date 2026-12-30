<!-- plan
status: abandoned
reason: NER was removed by 20261230-01-remove-ner
phase: 1 of 1
-->
# Plan: NER scan and memory optimization

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`. `Read first` paths are in that skill._

**Goal:** Lower NER RAM both when idle and at peak: repeated traffic does not keep the model loaded, a cold load is faster, RSS after an idle unload gets closer to the no-NER idle, and the burst peak drops (smaller batches, a UI setting for 1 or 2 parallel scans), all backed by before/after numbers.
**Branch:** perf/ner-scan-optimization (from development, pulled first)
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** measure first, then cut work that is not needed: (1) do not load the model when every text is already in the scan cache, (2) do not send non-prose fields (tool schemas, names) to the model, (3) remember a verified file hash so a reload skips the 197 MB SHA-256, (4) only then try ORT memory options for the residue, each gated by a measurement, (5) lower the peak with a smaller batch per run and a Privacy page setting for 1 or 2 parallel scans. Separate plans if needed: a smaller model (researcher looks for candidates first; needs an accuracy check on Indonesian names and addresses). Rejected for now: NER in a child process (removes all residue but is a multi-day architecture change; revisit if T6 leaves > 40 MB residue); pruning the model vocabulary (needs model re-export and quality checks).
**Assumptions:**
- The scan cache (`privacy/cache.rs`, key = SHA-256 of text + policy/NER version) is correct today; we only use its hits earlier.
- A field skipped by NER still gets the regex rules, so secrets detection does not change.
- Hash memo is safe when keyed by path + size + mtime and cleared on delete or a new version.
- Fake names and addresses only in fixtures; all CODER native (routrix: agy/opencode often fail).
**Out of scope:** model change or vocab pruning, child-process NER, UI changes other than the parallel scans select and the restart button.
**Security:** privacy behavior must not weaken: every text that reached NER before and can hold a person name or address in free text still reaches it (T3 tests list what is skipped); hash memo must not let a changed file load without a check (T4 test).
**Created:** 2026-12-26 22:25 (WIB)
**Updated:** 2026-12-27 (WIB)

Known from code reading (Explore, 2026-12-26):
- `pipeline.rs:141-159` `begin_inference` loads/warms the model even when every text is a cache hit.
- `walk.rs:11-43` sends system, all messages, reasoning, tool args, and tool name/description/schema strings; `MIN_TEXT_CHARS` = 4.
- `scan.rs:27-49` one scan per field; `ner/detector.rs:99-111` one `infer` per batch per field.
- `guard.rs:258-271` rescan of redacted fields misses the cache.
- `runtime.rs:159-161,215-217` SHA-256 of model (~197 MB) and ORT lib on every load.
- `gliner.rs:70-73` `ort::init_from(...).commit()` on every load; ORT env and dylib live for the process.
- Mira case on the VPS: same ~20 KB, 42-turn chat every minute, scan ~12 s, `nerPartial`; expected cache hits did not stop the 12 s.

Pre-plan check (2026-12-26, Docker, image = development @00d73bf, 4 cores, ~19 KB 40-turn chat with 6 tools, fake data, idle unload 1 min):

| Request | Wall ms | RSS after |
|---|---|---|
| 1st (cold load + scan) | 4,802 | 515 MB |
| Same body, repeats 2-4 | 307-332 | 516 MB |
| After idle unload (RSS 55 MB), same body again | 1,437 | 430 MB |
| Same body + 1 new message | 327 | 423 MB |

- Confirmed: the cache works for repeats, but a fully cached request still loads the model (55 -> 430 MB, +1.1 s).
- Not confirmed: a routrix cache miss for identical bodies. The Mira 12 s scans most likely come from a body that changes each minute (new text, e.g. time or new turns). T1 checks this; T3 then matters for changed text.

## Tasks

### [x] T1. Baseline harness and numbers

- Waits on: none
- Read first: references/code-rules.md
- Files: scratch only (Docker + `scripts/perf/` from PR #44, or a copy if not merged); results go into this plan
- Interface: replay one fixed ~20 KB, 40-turn chat request (fake data, a few tool definitions) N times against a Docker build of development with NER on
- Test: none: measurement task
- Edge cases: first request cold vs repeats warm; record `scanMs`, `nerPartial`, model loaded or not between repeats (request details + RSS)
- Verify: table in this plan: scan ms for request 1 and 2-5, count of texts sent to NER per request and how many are tool-schema strings, cold load ms (hash vs session build), RSS loaded / after unload / after Remove; plus why repeat 2 is (or is not) a cache hit

### [x] T1b. Shadow check for `log_only` without the model

- Waits on: T1
- Read first: references/code-rules.md
- Files: `apps/server/src/features/privacy/pipeline_shadow.rs`, `pipeline.rs`, `guard.rs` or `scan.rs` (edit, only what is needed) + tests
- Interface: the shadow check (what-if redaction for `log_only` findings, `pipeline.rs:250-281`) rescans the redacted copy with regex rules only; the real `redact` path keeps the model rescan as today
- Test: `log_only` request with a fake name -> 1 model run (counter), shadow result still reported; `redact` request with a fake name -> 2 model runs as today and output has no name left; text without names -> 1 run
- Edge cases: shadow finds a leftover regex hit -> reported as today; NER off -> no change; budget: the shadow pass no longer eats the 10 s budget for `log_only`
- Verify: `make test-rust` (privacy) pass; replay 20 KB with names (`log_only`): wall about the no-names value (~5.4 s, was 10.4 s)

### [x] T2. Skip the model when every text is cached

- Waits on: T1b
- Read first: references/code-rules.md
- Files: `apps/server/src/features/privacy/pipeline.rs`, `rules.rs` (edit), plus the cache-miss cause found in T1 if it is in `walk.rs`/`rules.rs`/`guard.rs`
- Interface: before `begin_inference`, check the cache for every text the request would scan; all hits -> use cached findings, no gate permit, no model load, idle timer not refreshed
- Test: a request scanned twice: second run makes 0 model calls and does not load an unloaded model; one changed message -> model runs only for that text; findings identical to the first run
- Edge cases: policy or NER version change -> cache miss, model runs; cache evicted (16 MiB) -> model runs; fallible `scan_text` path (bypasses cache today) keeps its behavior or is routed through the cache, decided by T1
- Verify: `make test-rust` (privacy) pass; T1 replay: repeats 2-5 scan ms near 0 and model unloads after the idle time while repeats continue

### [!] T3. Send only free text to NER (optional: only if T1 shows a real tool-schema share)

- Waits on: T2
- Read first: references/code-rules.md
- Files: `apps/server/src/features/privacy/walk.rs` or `scan.rs`, `ner/detector.rs` (edit)
- Interface: NER runs on message content, system prompt, reasoning and tool-call argument strings; it skips tool definition names, descriptions and JSON-schema strings, and texts under a small word count (constant, e.g. 3 words); regex rules still run on every field
- Test: request with tool schemas -> schema strings get regex findings, 0 NER calls; a fake name and address in a user message and in a tool-call argument -> still found; a 2-word text -> no NER call
- Edge cases: a person name in a tool description (rare, operator-written): documented as not scanned by NER; non-Latin text; empty strings
- Verify: tests pass; T1 replay: texts sent to NER per request drop by the schema share

### [x] T4. Remember verified file hashes

- Waits on: T1
- Read first: references/code-rules.md
- Files: `apps/server/src/features/privacy/ner/runtime.rs` (edit)
- Interface: after a successful SHA-256 check, keep (path, size, mtime, hash) in memory; a reload with the same tuple skips the hash; delete, new version, or a mismatch clears it and hashes again
- Test: second load skips hashing (counter); changed mtime or size -> full hash; file replaced with wrong bytes and new mtime -> load refused as today
- Edge cases: clock or filesystem with coarse mtime: also compare size; memo cleared on `Slot::clear`
- Verify: tests pass; T1 replay: first scan after an unload drops by the hash time (expected ~0.5-1 s on Linux)

### [x] T5. Cut the after-unload residue (measure-gated)

- Waits on: T2, T4
- Read first: references/code-rules.md
- Files: `crates/ner-engine/src/gliner.rs`, `vendor/orp/src/model.rs` or `apps/server/src/features/privacy/ner/runtime.rs` (edit, only what the winning try needs)
- Interface: try, one at a time, with RSS after unload measured each time: (a) init the ORT environment once instead of on every load, (b) disable the ORT CPU memory arena, (c) both; keep a change only if residue drops by >= 10 MB and warm scan ms rises <= 10 %
- Test: load -> unload -> load cycle 3 times keeps working (existing tests + one cycle test); RSS numbers in the plan for each try
- Edge cases: none kept -> task ends with the numbers and no code change
- Verify: tests pass; table of residue and warm scan ms per try

### [x] T6. Smaller batch per run (measure-gated)

- Waits on: T1
- Read first: references/code-rules.md
- Files: `apps/server/src/features/privacy/ner/batch.rs` (edit `BATCH_WORD_BUDGET`)
- Interface: measure 480 (today), 240 and 120 padded words per `infer`; keep the smallest value whose burst peak drops >= 50 MB and whose warm scan time rises <= 20 %; else keep 480
- Test: existing batch planner tests still pass with the new value; a text longer than one batch still yields findings from every chunk
- Edge cases: one chunk longer than the budget still runs alone (as today)
- Verify: table of peak RSS and scan ms per value (10 parallel requests, 2 KB and 20 KB)

### [x] T7. Parallel scans setting (1 or 2) on the Privacy page

- Waits on: T1
- Read first: references/code-rules.md, DESIGN.md
- Files: `apps/server/src/features/privacy/inference_gate.rs`, `ner/config.rs`, settings validation (edit); web: `NerReadyControls.svelte`, `privacy-ner-config.ts`, `privacy-types.ts`, `ner-state.svelte.ts` (edit) + tests
- Interface: `privacyFirewall.ner.concurrency` = 1 | 2 (default 2), select "Parallel scans" next to "Free RAM after idle", help text "1 uses less RAM, 2 is faster when busy"; the gate reads the live value: lowering it lets running scans finish and limits new ones, raising it frees a slot at once; no restart
- Test: server rejects 0, 3 and non-numbers (400); setting saved and read back; with 1, two concurrent scans never overlap (gate test); change 2 -> 1 -> 2 at runtime keeps the count right; web: select shows 2 options, saves, reload keeps the value
- Edge cases: missing field in an old policy -> 2; Test text previews share the same gate
- Verify: `make test-rust`, `make test-unit`, `make check`; Playwright privacy-ner spec passes; peak RSS with 1 vs 2 in the T8 table

### [x] T9. Restart server from Settings

- Waits on: T7
- Read first: references/code-rules.md, DESIGN.md
- Files: server: new `apps/server/src/features/system/` (or the existing settings feature) handler + route in `routes.rs`/`api.rs`, the server main/serve loop for graceful stop and re-exec; web: Settings page section + API client + tests; docs: `docs/deployment.md`, `docs/docker.md`, `docs/performance.md`
- Interface: `POST /api/system/restart` needs a session, `Origin` + CSRF and a fresh re-auth (same rules as other sensitive actions, `shared/http/reauth.rs`); it answers `202`, then the server stops accepting, waits for in-flight requests up to 10 s, and re-execs its own binary (`std::env::current_exe()`, same args and env; Unix `exec`, same PID, so Docker and systemd see no exit). Settings shows "Restart server" with a confirm dialog asking for the password, then "Restarting…" and polls `/api/health` (or the existing health route) until it answers, then reloads data. A console log entry records who restarted and when.
- Test: no session -> 401; no CSRF/Origin -> 401 (codebase convention); no or wrong re-auth -> 401/403 as the reauth module does; good request -> 202 and the restart hook is called once (restart behind a trait or fn pointer so tests do not exec); in-flight request finishes before the stop (drain test); exec failure -> server keeps running and logs an error; web: button, dialog, wrong password message, success flow with a mocked API
- Edge cases: a second restart while one is pending -> 409; non-Unix build -> route answers 501 (feature unavailable); sessions survive (stored in the DB), so no new login after restart; streaming responses longer than 10 s are cut
- Verify: `make test-rust`, `make test-unit`, `make check`; Docker: click flow via API (login, reauth, POST) -> container keeps running (same container start time), RSS back to the boot value, dashboard answers again

### [x] T8. Results and docs

- Waits on: T1b, T2, T4, T5, T6, T7, T9
- Read first: none: docs only
- Files: this plan, `docs/ner.md`, `docs/performance.md`, `docs/privacy-firewall.md` (what NER skips, parallel scans setting)
- Interface: before/after table from T1 replay; note which fields NER skips and that cached texts do not load the model
- Test: none: docs only
- Edge cases: none
- Verify: `make test-rust`, clippy, fmt, `make check` pass after the last edit; Docker build ok

## Review focus

- A text that can hold a real name or address no longer reaching NER (T3): covered by T3 tests
- A cache hit that returns stale findings after a policy or model change (T2): covered by T2 edge cases
- A changed model file loading without a hash check (T4): covered by T4 test
- Gate count wrong after a runtime change of parallel scans (T7): covered by T7 tests
- Restart reachable without session, CSRF or re-auth, or killing the server when exec fails (T9): covered by T9 tests

## T1 results (2026-12-27)

Docker image of development @56b1d80 (`routrix-ner-scan:base`), 4 cores, `MALLOC_ARENA_MAX=2`, NER on, person and
address `log_only`, idle unload 1 min, upstream is a dummy key (401 -> 502 right away, so wall time is almost all
privacy work). Fake names and addresses only. Harness: scratch `ner-cache-test/t1.py`, `probe.py`, `probe2.py`.

| Case | Wall ms | `scanMs` | Peak / RSS after |
|---|---|---|---|
| Boot | – | – | 26 MB |
| C0 first scan ever, 2 KB (cold load) | 2,819 | 1,635 | 479 / 451 MB |
| C0 warm scan, 2 KB | 1,473 | 625 | 498 / 451 MB |
| C6 fresh 5 / 10 / 20 KB | 5,180 / 6,791 / 11,538 | 2,356 / 3,556 / 5,422 | 709-710 / 450 MB |
| C1 19 KB 40-turn chat + 6 tools, 1st / repeats 2-4 | 3,456 / 251-304 | 1,717 / 0 | 630 / 451 MB |
| C3 same chat, system prompt changes each time | 1,869-1,883 | 818-832 | 646-720 / 466 MB |
| C4 same chat + one new turn each time | 326-356 | 56-58 | 459 MB |
| C5 6 fresh tools + tiny msg / tiny msg only | 337 / 267 | 87 / 22 | 459 MB |
| C7 10 parallel x 2 KB (avg / max) | 8,911 / 14,363 | – | 782 MB, 460 MB after 20 s |
| C7 10 parallel x 20 KB (avg / max) | 25,188 / 32,674 | – | 953 MB, 458 MB after 20 s |
| After idle unload | – | – | 54-57 MB |
| C2 fully cached chat after unload | 1,549 | 1,231 | 436 / 413 MB |
| After Remove (5 s) | – | – | 57 MB |
| 20 KB, NER off | 540 | 11 | 21 MB |
| 20 KB without names / with names (log_only) / with names (redact) | 5,443 / 10,431 / 10,397 | 5,193 / 5,088 / 5,043 | – |

`sha256sum` of the three NER files (218 MB) in a Linux container on the same machine: 1,072-1,123 ms; on the VPS 494 ms
with a warm page cache and 5,628 ms cold.

Findings:
- T2 confirmed: a fully cached request after an unload loads the model again (54 -> 413 MB, +1.2 s).
- The scan cache works: identical repeats cost 0 ms; a changed system prompt or a new turn re-scans only that text.
- T3 dropped: 6 fresh tool definitions add about 65 ms on a first request and are cached after that.
- T4 confirmed: the cold load is about 1.0-1.2 s locally and the file hash alone is about 1.1 s with `sha256sum`.
- T5 ceiling: the residue after unload is about 30 MB (26 -> 54-57 MB). T5 can save at most that.
- New: when the text has a name or address, the model runs twice. Pass 2 is the guard rescan of the redacted copy
  (`guard.rs:258` via `pipeline.rs:250-281`, shadow check for `log_only`, real redaction for `redact`); the redacted
  text has a different cache key. It doubles wall time (5.4 s -> 10.4 s for 20 KB) and is not in `scanMs`
  (`report.rs:188` is set before it). Both passes share the 10 s budget, so pass 2 can run out on big texts. Proposed
  as a new task after a decision: how much of the rescan must use the model.


### T1 extra cases (2026-12-27, same image and setup; scratch `probe3.py`, `probe4.py`)

| Case | Wall ms (avg / max) | `scanMs` | Peak / RSS after |
|---|---|---|---|
| C9 10 parallel x 20 KB, no names | 25,000 / 31,693 | up to 31,395 (includes gate wait) | 841 / 519 MB after 15 s |
| C9 10 parallel x 20 KB, with names | 25,279 / 32,253 | up to 32,001 | 847 / 513 MB |
| C12 20 parallel x 20 KB, with names | 27,837 / 33,004 | up to 32,730 | 878 / 550 MB |
| C15 one 60 KB text, with / without names | 10,576 / 10,868 | 10,265 / 10,478, `nerPartial` | 618 / 549 MB |
| C14 English 5 KB with names | 4,005-5,275 | 1,600-2,359 | 623-695 MB; person and address found |
| C14 Indonesian 5 KB with names | 3,063 | 1,363 | 618 MB |
| C16 Mira-like: system prompt changes every 40 s, unload after 1 min | 2,698-4,440 per request | 1,362-2,154 | 451 MB during, 54 MB 95 s after the last |

Findings:
- Under a burst the 2-run gate is the limit: waits reach about 30 s (`PERMIT_WAIT_CAP`), so names or no names give the
  same wall time; many requests end `nerPartial`. Peak stays under 900 MB even with 20 parallel 20 KB requests in this
  setup (the VPS peaked at 1,176 MB with real coding-agent traffic).
- Above about 50 KB the 10 s budget always runs out (`nerPartial`), with or without names.
- English text costs more per KB than Indonesian (about 1.2-1.7x for 5 KB); both categories are found.
- The Mira pattern (new text more often than the idle time) keeps the model loaded by design; it unloads about 1 min
  plus one 30 s tick after the last scan. T2 does not change this; only a longer gap or no NER for that client does.
- The per-request `nerPartial` count from request details was not reliable under bursts (the list lagged), so it is
  left out.

## T5/T6 results (2026-12-27, native macOS release builds)

Docker (OrbStack) stopped answering, so the replay ran on native release binaries on the dev Mac
(4+ cores, system allocator, no `malloc_trim`). Same cases as T1; harness scratch `t1n.py`.
macOS RSS is noisy: the same binary varied up to 250 MB in burst peaks between runs, so only
trends seen in every run count. Numbers are MB and ms.

| Metric | head (3 runs) | b240 (2 runs) | b120 (2 runs) | envonce (1 run) |
|---|---|---|---|---|
| Single 20 KB scan peak | 779-821 | 655-722 | 627-646 | 555 |
| Burst 10x20 KB peak | 947-1073 | 873-898 | 676-713 | 1239 |
| Burst 10x2 KB peak | 704-974 | 839-866 | 669-711 | 746 |
| Warm 2 KB scan ms | 454-784 | 439-660 | 438-453 | 453 |
| 20 KB scan ms | 3777-6251 | 3701-5467 | 3791-3980 | 3766 |
| Burst 10x20 KB avg ms | 21310-22135 | 25352 (one run stalled) | 22170-22396 | 21299 |
| RSS after unload | 126-218 | 146-344 | 237-270 | 175 |

- T6: kept 120. Peak drops about 150 MB for one scan and 250-300 MB in a 20 KB burst, in
  every run; scan time within 5 %. 240 sits between. Planner tests already cover 120.
- T5: no code change. The residue after unload is inside head's own run-to-run range on
  macOS, and glibc residue can only be measured on Linux. CPU arena off: not exposed by the
  ort rc.9 builder. Re-check `envonce` on Linux (Docker or the VPS) before any change.

### Before/after (base = development @56b1d80, head = this branch, native macOS)

| Case | base wall/scan ms | head wall/scan ms |
|---|---|---|
| Fresh 5 KB with a name | 2739 / 1167 | 1376 / 1016 |
| Fresh 20 KB with a name | 8158 / 3933 | 4342 / 3891 |
| Burst 10x2 KB, slowest | 7683 | 4567 |
| Fully cached body after unload | 1454 / 899, RSS 600 (model loaded again) | 546 / 0, RSS 197 (model stays out) |

The wall time drop is T1b: the `log_only` shadow check no longer runs the model a second time.
Peak RSS for base vs head was not compared on macOS (noise above); see T6 rows for the batch effect.

## Linux check (2026-12-27, Docker came back)

Same `t1.py` harness and setup as T1 (Docker, 4 cores, `MALLOC_ARENA_MAX=2`). Images built from this
branch with only the batch constant changed (`l480`, `l240`, `final` = 120) and one with the T5
`OnceLock` change (`lenv`, on 240 because a worktree checkout failed between builds). Two runs each.

| Metric (MB / ms) | base (dev) | 480 | 240 | 120 (kept) | envonce (240) |
|---|---|---|---|---|---|
| Single 20 KB scan peak | 710 | 584-591 | 485-499 | 453-456 | 498 |
| Burst 10x20 KB peak | 953 | 881-896 | 627-664 | 497-501 | 622 |
| Burst 10x2 KB peak | 782 | 730-751 | 592-607 | 498-499 | 615 |
| Warm 2 KB `scanMs` | 625 | 648-877 | 605-622 | 606-902 | 567 |
| 20 KB `scanMs` | 5422 | 5326-7262 | 5206-5310 | 5049-9676 | 6577 |
| Burst 10x2 KB avg ms | 8911 | 3793-5531 | 4919-5029 | 5080-6429 | 4214 |
| Burst 10x20 KB avg ms | 25188 | 24521-24642 | 24740-25612 | 25117-25417 | 24782 |
| RSS after unload | 54 | 67-86 | 70-78 | 66-70 | 69-72 |
| Cached body after unload | 1549 ms, RSS 414 | 575 ms | 604 ms | 585 ms, RSS 67 | 591 ms |

- T6 confirmed on Linux: 120 cuts the burst peak by about 390 MB against 480 with the same
  single-scan time (the 9676 ms run was noise; the second run gave 5049). A burst of short
  texts can take about 20 % longer.
- T5 still no change: envonce residue 69-72 vs 70-78 for the same batch, under the 10 MB bar.
- Residue after unload: no regression. Two more base runs gave 53-74 MB (first run 54-57),
  and 120 gives 63-70 MB, inside that range. The first base run was just the low end.
