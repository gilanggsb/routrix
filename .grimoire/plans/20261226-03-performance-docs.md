<!-- plan
status: in-progress
phase: 1 of 1
-->
# Plan: Performance and RAM guide

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`. `Read first` paths are in that skill._

**Goal:** One page answers "how much RAM and CPU does Routrix need, and why does RSS move", with measured numbers and a way to re-measure, so operators can size a server and debug high RAM without reading plans.
**Branch:** docs/performance-guide (from development, pulled first)
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** new `docs/performance.md` + small stdlib-only scripts in `scripts/perf/`; other docs keep a short summary and link to it. Rejected: grow `docs/docker.md` (mixes install and sizing; systemd users miss it); keep numbers only in plans (not user docs).
**Assumptions:** numbers come from the measured runs already in `.grimoire/plans/20261226-01-*.md`, `20261226-02-*.md`, `20261225-01-*.md` and the VPS runs of 2026-12-26 (described as "4-core, 8 GB VPS, Docker", no host names); scripts use Python 3 stdlib + POSIX shell, no new dependency; fake names and addresses only; all CODER native.
**Out of scope:** new measurements beyond a smoke run of the scripts; CI perf job; code changes.
**Security:** none: docs and local scripts only; the load script reads the API key from an env var and never prints it (checked in T1).
**Created:** 2026-12-26 12:08 (WIB)
**Updated:** 2026-12-26 12:08 (WIB)

Sources of numbers (already measured): pricing sync 103 -> 29 MB peak, login +38 MB -> flat (20261226-01);
NER idle 245 -> 61 MB after unload, burst 795/764 MB, cold load ~1.1 s, Remove 366 -> 73 MB (20261226-02);
NER latency by size, 2-run cap, 10 s budget (docs/ner.md); VPS without NER: idle 38 MB, 35-request peak 56 MB;
VPS with NER: ~600 MB loaded, 1.18 GB peak, 94 MB after unload; arena A/B 100 -> 51 MB (PR #40).

## Tasks

### [ ] T1. Measurement scripts

- Waits on: none
- Read first: references/code-rules.md
- Files: `scripts/perf/rss-sample.sh` (new), `scripts/perf/load.py` (new)
- Interface: `rss-sample.sh <docker-container|pid> [interval_s]` prints `epoch rss_mb` lines until stopped (docker top for a container, ps for a pid); `load.py --base URL --model M --waves 5,10,20 [--pii] [--size-kb N] [--timeout S]` reads the key from `ROUTRIX_API_KEY`, sends parallel non-stream `/v1/chat/completions` per wave, prints per-wave count, status codes, avg/max latency as JSON
- Test: smoke run of `load.py` against a local stdlib stub server (in the scratch area, not committed) -> JSON with 200 codes; missing `ROUTRIX_API_KEY` -> exit 2 with a message, no traceback; key never appears in output (grep)
- Edge cases: 5xx or timeout per request: counted, run continues; `--pii` text uses fake names/addresses only; container not running: rss-sample exits 1 with a message
- Verify: `python3 -m py_compile scripts/perf/load.py` and `sh -n scripts/perf/rss-sample.sh` -> ok; smoke run output as above

### [ ] T2. docs/performance.md

- Waits on: T1
- Read first: none: docs only
- Files: `docs/performance.md` (new)
- Interface: sections: Sizing (min/recommended RAM and CPU, with and without NER, suggested `mem_limit`); Measured RAM by state (one table: boot, idle, pricing sync, login, request burst, NER loaded, NER burst peak, after unload, after Remove; Docker and VPS columns); Latency under load (waves, NER per text size, cold load); What uses RAM and why (glibc arenas, pricing sync, Argon2id, NER/ORT, trims); Settings (MALLOC_ARENA_MAX, idleUnloadMinutes, pricing sync interval, NER cap 2) with trade-offs; How to measure (T1 scripts, steps, macOS RSS caveat); Troubleshooting high RAM (model never unloads -> find the client in Usage request details; RSS stuck after burst; macOS footprint)
- Test: none: every number traces to a source listed in this plan; no host names, tokens, or real addresses (grep)
- Edge cases: numbers from different setups: label each table with its setup; macOS vs Linux RSS: say which is honest
- Verify: page under ~300 lines; links resolve (`grep -o '](docs/[^)]*'` targets exist)

### [ ] T3. Link and trim other docs

- Waits on: T2
- Read first: none: docs only
- Files: `README.md` (docs list), `docs/docker.md` (Memory section), `docs/deployment.md` (Memory), `docs/ner.md` (Performance and RAM) (edit)
- Interface: each keeps a 2-4 line summary and links to `docs/performance.md`; detailed tables live only in performance.md (ner.md keeps its NER limits table)
- Test: none: docs only
- Edge cases: anchors other docs link to (e.g. `ner.md#performance-and-ram`) still exist
- Verify: `grep -rn "performance.md" README.md docs` -> link in all four; `make check` -> pass

## Review focus

- A number without a source or with the wrong setup label: covered by T2 Test line
- Private data (host names, real addresses, keys) in docs or scripts: covered by T1 and T2 greps
