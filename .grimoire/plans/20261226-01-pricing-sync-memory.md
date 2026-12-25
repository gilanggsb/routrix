# Pricing catalog sync memory

Status: done (2026-12-26). Branch after approval: perf/pricing-sync-memory (from development).

## Why

Production (gila-vps, NER off) idles at ~150-190 MB RSS with a 310 MB peak in the first minutes; a fresh
server starts at ~3-7 MB. Local release server with an empty DB: RSS 7 MB at boot+55 s, 113 MB at boot+65 s,
stays there. Cause: the pricing sync that runs at boot+60 s (`catalog_sync.rs:35`).

- `https://models.dev/api.json` today: 7.5 MB JSON, 330 providers, 10,822 models (cap 16 MiB).
- The body is parsed twice into a full `serde_json::Value` (`parse_models_dev_catalog` catalog_sync.rs:295,
  `parse_context_windows` context_windows.rs:15). A `Value` tree is many times the text size.
- Every successful request reloads and parses the whole `rates` kv blob into a `Value` and a BTreeMap
  (`load_synced_pricing_catalog` pricing.rs:45-66, via `calculate_usage_cost` pricing.rs:121-135; callers
  gateway/executor_io/success.rs:217, gateway/streaming/usage.rs:49). `backfill_zero_usage_costs` does it too.
- glibc keeps the freed heap (main arena, brk), so `MALLOC_ARENA_MAX=2` (PR #40) does not help here.

## Targets

- Idle RSS after the boot sync: <= 50 MB in Docker (linux, glibc), from ~113-150 MB. Peak during the sync:
  <= 60 MB.
- No change in costs, model keys, context windows, sync settings, API responses or stored kv format.
- Per-request cost: no JSON parse; a map lookup.

## Tasks (all CODER: native)

### P0: baseline in Docker
Goal: real numbers before the change. No code change in `apps/`.
- Script in the plan's scratch area (not committed) or a short `docs/`-free note: run the current image with a
  fresh DB and network, sample RSS every 0.5 s for 120 s, then 50 dashboard chat requests that succeed
  through a local mock upstream (or count cost with the existing test fixture).
- Record: RSS before sync, peak during sync, after sync, after 50 requests. Add the table to this plan.
Accept: numbers in this file; nothing else changes.

### P1: one typed parse of the catalog
Files: new `features/usage/catalog_parse.rs`, `catalog_sync.rs`, `context_windows.rs`.
- One `serde_json::from_slice` into typed structs (`#[derive(Deserialize)]`, borrowed `&str` where possible,
  unknown fields skipped) that yields both the rates map and the context-window map in one pass.
- Keep the same output: two keys per model (`prov/model` and the vendor-stripped base), same skip rules for
  missing or zero prices, same context-window keys. 304 path unchanged.
- Drop the second parse at catalog_sync.rs:209.
- Tests: golden test on a trimmed real models.dev fixture (a few providers, edge cases: missing cost,
  zero cost, cache price, duplicate base names, non-object entries) that asserts the new parser gives exactly
  the old maps. Write it first against the old functions, then switch.
Accept: existing pricing tests (db_tests/proxy_pricing_tests.rs, api_tests/proxy_pricing_tests.rs,
context_windows test) pass unchanged; the new golden test passes; catalog_sync.rs shrinks.

### P2: in-memory pricing table
Files: `features/usage/pricing.rs` (split if > 300 lines), `catalog_sync.rs`, the pricing handlers, the
`Database`/state holder.
- Hold the synced rates and the overrides in an `Arc<PricingTable>` behind a lock (`RwLock` or `ArcSwap`-like
  with std only). Load lazily on first use; replace on a successful sync write, override PATCH/DELETE, and
  backup restore/import.
- `calculate_usage_cost` and `backfill_zero_usage_costs` read the table; no per-request kv read or parse.
- Same precedence as today (override > synced > none) and same rounding.
Accept: new tests for invalidation (sync, patch, delete) and precedence; existing tests unchanged; cost
results identical on the P1 fixture.

### P3: give freed memory back after the sync
Files: new `shared/alloc.rs` (or similar), `catalog_sync.rs`.
- After a sync that parsed a body (200 path), call `libc::malloc_trim(0)` under
  `#[cfg(all(target_os = "linux", target_env = "gnu"))]`; no-op elsewhere. `libc` is already a dependency.
- One `unsafe` block with a SAFETY comment; run it in `spawn_blocking` (trim can take a few ms).
Accept: builds on macOS and Linux; clippy clean.

### P4: verify and document
- `make test-rust`, clippy, fmt, deny. Docker build.
- Repeat the P0 run on the new image; add the after-table. Target met or explained.
- Update `docs/docker.md#memory` with the pricing sync note and the new numbers.
Accept: numbers in this file, docs updated.

## P0 results (2026-12-26, before)

Docker image from development @3c3303a (glibc, `MALLOC_ARENA_MAX=2`), 4 cores, fresh DB, network on, RSS of
the server process sampled every 0.5 s:

| Phase | RSS |
|---|---|
| boot, 0-55 s | 13 MB |
| sync window, 55-110 s | 13 -> peak 103 MB |
| after sync, 100-110 s | 100 MB |

- Stored blobs after sync: kv `rates` 929,182 bytes, `context_windows` 81,730 bytes, `meta` 121 bytes. The
  `rates` blob (~0.9 MB) is parsed into a `Value` on every successful request today.
- The request phase could not be measured end to end: the outbound guard rejects private upstream addresses
  (`host.docker.internal`), so a local mock upstream is refused ("invalid request"). P2 is verified by tests
  and by the absence of per-request parses, not by RSS.
- Harness (not committed): scratchpad `p0/run.sh IMAGE LABEL`.

## P4 results (2026-12-26, after P1-P3)

Same harness, image from this branch @ccabe9d:

| Phase | Before | After |
|---|---|---|
| boot, 0-55 s | 13 MB | 13 MB |
| sync peak | 103 MB | 29 MB |
| after sync | 100 MB | 24-29 MB |

- Target met: idle after sync <= 50 MB, sync peak <= 60 MB.
- P1 output checked byte for byte against the old parsers on the full models.dev catalog (7.5 MB, 10,822
  models). Parse time in a debug test: 1.0 s -> 0.28 s.
- `make test-rust` 2041 passed, 0 failed; clippy `-D warnings`, fmt, `cargo deny` clean; Docker build ok.
- Found while measuring, not fixed here: each dashboard login (argon2 password hash) leaves ~20 MB in RSS
  (24 -> 44 -> 44 -> 63 MB over 3 logins). Follow-up: trim after password hashing.

## Risks

- Typed parse rejects an entry the `Value` path accepted: mitigated by the golden fixture with odd entries
  and by skipping bad entries instead of failing the whole sync.
- Stale cache after a restore or import: invalidate there too; covered by a test.
- `malloc_trim` is glibc-specific: cfg-gated; Docker image is glibc (distroless cc-debian12).

## Not in scope

- Bytes -> Vec copy in `shared/outbound/http_client.rs:43-49` (one extra copy of the body; small next to the
  `Value` tree). Revisit if P4 misses the target.
- Privacy catalog regexes and the cl100k tokenizer (lazy, one-time, est. 10-30 MB).
