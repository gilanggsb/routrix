# Perf audit: probe details (2027-01-02)

Target: branch feat/probe-details (probe drawer, detail endpoint, sample collector).

## Status (2027-01-02): both findings fixed, not committed

- Reply cap 64 KiB, pending SSE frame cap 2 MiB. Real collector, 256 KiB reply, release, median of 3: 7.52 s before, 0.47 s after. (The table below is a separate parse-only estimate and reads higher.)
- Detail poll: backs off and stops after 5 failures. Lasting error: 23 requests in 14 s before (never stopped), 5 after.

## Findings

apps/server/src/features/probe/send.rs:883 | Medium | backend | Provider/Model replies stream with no size cap (gateway max_total_bytes is unset by default; only the 120 s timeout), and every chunk re-parses the whole reply, so CPU grows O(n^2) on async worker threads. Older than this branch. | Cap raw_text and sse_buf in SampleCollector (for example 64 KiB; a normal reply is about 2 KiB) and end the sample at the cap.
frontend/web/src/features/probe/state/probe-state.svelte.ts:421 | Low | frontend | The detail poll retries every 600 ms with no backoff or stop on a lasting error (404 after a server restart, 401, network down) while the drawer is open. | Stop on 401/404; back off on other errors.

## Measured

lmfpd::parse_numbers, release build, median of 5, text that never reaches the count. Stream total assumes 16-byte chunks.

| reply | one parse | whole stream CPU |
|---|---|---|
| 2 KiB | 0.017 ms | under 0.1 s |
| 32 KiB | 0.27 ms | 0.3 s |
| 256 KiB | 2.2 ms | 18 s |
| 1 MiB | 5.1 ms | 166 s |

## Checked, no finding

- Detail memory: 20 runs x 3 samples x 32 KB, about 2 MB.
- Detail copy per chunk: capped at 32 KB.
- Custom target stream: capped at 2 MiB by the outbound client (still costly above 256 KiB; the same fix covers it).
- Poll cost: one drawer, two requests per 600 ms, each one settings query.
- Detail timer: stops on close, unmount, and after a finished run.

## Not confirmed

- Whether your providers ever send more than 32 KiB to a probe prompt: check output tokens of probe requests in usage history.

Perf audit: 2 findings (0 high). Not confirmed: 1. Budgets: none set in project (backend has no default). Not run: profiling of a live run, load test, bundle size, render timing on a device, end-to-end CPU measurement of the server.
