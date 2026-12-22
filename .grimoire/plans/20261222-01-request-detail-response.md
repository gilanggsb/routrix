# Plan: Response metadata in Inspect JSON + compact request table

- Status: in progress
- Branch: feat/privacy-firewall-phase2 (user choice)
- Size: Medium (3 tasks, no DB migration)

## Goal
1. Inspect JSON shows what happened to the response, not only headers: status, finish reason,
   token usage, latency, stream flag, privacy restore stats. No body is stored (docs/logging.md:44).
2. The request table (RequestDetailsPanel) stops stacking 2–3 chips per row. One line per row.

## Out of scope
- Debug capture of bodies (opt-in, TTL). Separate plan later.
- Retention/prune of requestDetails.

## Tasks

### T1: Store response metadata in request detail data (backend)
- CODER: native
- Files: apps/server/src/features/gateway/executor.rs, executor_io.rs, streaming.rs, tests
  (streaming.rs tests, api_tests/privacy_gateway_tests.rs or a gateway detail test).
- Change: add `data.response` object for every recorded request (success, error, blocked, stream):
  `{ "status": u16, "stream": bool, "finishReason": string|null, "usage": {"prompt","completion","cached"}|null,
  "latencyMs": u64, "firstByteMs": u64|null (stream only) }`.
  Reuse the usage values already parsed for usageHistory; finish reason from the final choice /
  stop_reason / response.status of the client format. Timer starts when the request is admitted.
- Acceptance:
  - non-stream success, stream success, upstream error, privacy block each record `data.response`
    with correct status and stream flag (tests).
  - finishReason and usage present when upstream sends them; null when not (test both).
  - No body text, header value or secret is added. Existing detail keys unchanged.
  - `make test-rust` green.

### T2: Response section in the Inspect modal (frontend)
- CODER: native
- Files: frontend/web/src/features/usage/logic/detail-blocks.ts, ui/RequestDetailModal.svelte,
  src/lib/api-client.ts (types if needed), tests/feature-logic.test.ts.
- Change: parse `data.response` + `data.privacy.restore` into a "Response" block in the summary grid:
  Status, Finish reason, Tokens (prompt / completion / cached), Latency (and first byte for stream),
  Stream yes/no, Restore (restored / unresolved / invalid). Missing fields render "—". Raw JSON accordion stays.
- Acceptance: unit tests for the parser (full, partial, missing `response`, old rows);
  `npm run check` 0 errors; follows DESIGN.md tokens.

### T3: Compact status cell in the request table (frontend)
- CODER: native
- Files: frontend/web/src/features/usage/ui/RequestDetailsPanel.svelte, UsagePage.css,
  frontend/web/src/features/settings/logic/privacy-pure.ts, tests/feature-logic.test.ts.
- Change: status cell = HTTP code chip + at most ONE privacy chip, picked by priority:
  privacy error > Blocked > "N redacted" > "shadow failed" > "N findings" > none (0 findings shows nothing).
  Everything else (restored count, shadow ok, rules, scan ms) moves to the tooltip.
  Chips do not wrap (nowrap). Row padding back to the base `.rx-table` value; model cell keeps
  "via X" but on one line where width allows.
- Acceptance: pure function `pickPrivacyChip` with unit tests for each priority case; one-line rows
  at >=1020px in the existing Playwright privacy spec (or a new assertion); `npm run check` 0 errors.

## Verification (after T3)
`make test-rust`, `npm run test:unit`, `npm run check`, `npm run build`, privacy Playwright spec.
