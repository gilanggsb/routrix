<!-- plan
status: abandoned
phase: 1 of 1
-->
# Plan: Live Authenticated Usage Smoke

**Goal:** Verify the real dashboard and production-auth backend against isolated synthetic SQLite data, without usage-route mocks, provider traffic, user credentials, schema changes, or dependency changes.
**Branch:** feat/usage-phase1-parity
**Baseline:** `40222e646d9911029cd034465abc95350868f018`
**Approved:** User explicitly approved a task-owned private temporary synthetic auth configuration under `/private/var/folders/q8/sp5k2qj52mq4kr14cjsjz6h00000gn/T/opencode`; generated runtime material must never be printed, shell-read, logged, or committed. Smoke changes remain uncommitted.
**Closed (2026-12-31):** Marked `abandoned` during plan-status audit — one-off uncommitted smoke plan no longer actively tracked.

## Task

### T1. Real authenticated usage dashboard smoke

- **Implementer files:** new focused smoke script/test/config only, plus `.grimoire/progress.md` factual tracking; no public API/schema/dependency changes.
- **Contract:** launch the actual local production server with task-owned synthetic auth config and isolated temporary SQLite; seed synthetic usage data through the authenticated supported path; exercise dashboard UI and real API responses for stats, history, breakdown, request-detail options, metadata filters, and pagination. Verify unauthenticated usage access returns 401 and returned details remain sanitized where supported. Do not route-mock usage endpoints and do not invoke providers or external network.
- **Security/cleanup:** generate synthetic auth/session values programmatically; private mode; keep values in process/runtime files only; cleanup only task-owned processes, ports, temporary auth, database, and browser artifacts on success or failure.
- **Edge cases:** unauthenticated request is 401; empty/out-of-range pagination retains metadata; filters isolate synthetic metadata; sanitized details omit sensitive fields; no outbound provider request is made.
- **Verify:** focused smoke command, then repository formatter/type/compile checks relevant to changed files; report counts and cleanup without sensitive output.

## Review gate

Independent review starts only after implementation and coordinator checks complete, with the complete diff and check evidence. New smoke changes remain unstaged/uncommitted.
