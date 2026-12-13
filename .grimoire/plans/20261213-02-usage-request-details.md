<!-- plan
status: done
phase: 3 of 3
-->
# Plan: Usage Phase 4 — Request Details Filters and Pagination

**Goal:** Add authenticated metadata-only filtering and pagination to `/api/usage/request-details` while preserving recursive sanitization and existing default behavior; add independent responsive Usage UI controls.
**Branch:** feat/usage-phase1-parity
**Baseline:** Phase3 committed at `c20fa38d114dbfe4b4856f43c121560d76e5955f`.
**Approved:** User approved Phase4 via “yauds gas kerjain”. No migration, dependency, body storage, secret exposure, merge, push, or Phase4 commit.

## Tasks

### [x] T1. Backend request-details filters/pagination

- Files: `apps/server/src/features/usage/{handlers,repo}.rs`, API tests/module registry, usage API docs; only additional backend files if required by existing contract.
- Contract: authenticated GET accepts optional `provider`, `model`, `status`, `startDate`, `endDate`, `page>=1`, `pageSize 1..100`; defaults preserve latest 100, page 1/pageSize 100. Response is additive `{details,pagination:{page,pageSize,total,totalPages}}`.
- Semantics: auth before validation; invalid params 400; duplicate query keys use first value; parameterized SQL; stable `timestamp DESC,id DESC`; empty/out-of-range pages retain pagination metadata; date filters use canonical UTC timestamps and reject invalid dates; only stored provider/model/status/timestamp metadata is used. Recursive sanitization remains unchanged and no prompt/response body is added or exposed.
- Verify: focused invalid/auth/filter/date/pagination/default/empty tests, `cargo fmt --check`, default and e2e-fixture Rust tests/checks.

### [x] T2. Authenticated request-details option metadata (review APPROVED)

- **Approved expansion:** user chose option 2: add an authenticated GET enumeration endpoint exposing only distinct provider/model values present in stored request details, not a paginated page or top-N breakdown.
- Values are deduplicated, deterministically sorted, and null/empty values omitted and documented; no secrets, request bodies, or provider data. No migration or dependency. Authenticate before processing; avoid N+1.
- Add backend tests for authentication, completeness, dedupe/sort, null/empty behavior, and privacy; update route constants and API docs.
- Verify Rust fmt, check, default and e2e-fixture tests; independent backend review before T3.

### [x] T3. Frontend request-details filters/pagination (review APPROVED)

- Files: usage API types/service, `RequestDetailsPanel.svelte`, `UsagePage.svelte`, `UsagePage.css`, unit/fixture tests; preserve existing controls and APIs.
- Contract: provider/model/status/date-range controls use only stored metadata/current safe response data; pagination; independent loading/error; period selector does not silently filter details and UI labels this; no unnecessary pricing/breakdown refetch; stale response guard; accessible responsive 375px layout.
- Verify: unit tests for query/state/pagination/stale/error/empty; fixture Playwright tests for filters, pagination, mobile; `npm run check`, build.

## Review gates

- T1 was independently reviewed APPROVED.
- Expanded T2 backend is independently reviewed before T3.
- T3 is reviewed independently with UI review rules before final validation.
- At most three fix rounds per task; no self-approval.

## Limitations to document

- Filters are restricted to provider, model, status, and timestamp/date fields present in `requestDetails`; no prompt/response-body filtering or storage is added.
- Details have their own filters and are not affected by the Usage summary period selector unless explicitly requested through date filters.
