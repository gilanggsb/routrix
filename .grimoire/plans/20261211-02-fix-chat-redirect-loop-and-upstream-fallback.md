<!-- plan
status: done
phase: 1 of 1
-->
# Plan: P13 Fix Local Chat Redirect Loop & Upstream Auth/Quota Fallback

**Goal:** Eliminate the `/dashboard/chat -> /dashboard/login -> /dashboard/chat` refresh loop when `/api/dashboard/chat/completions` (or any dashboard mutation) receives an upstream `401`/`403` or non-session `401` denial, ensure combo fallback continues across upstream `401`/`402`/`403` rejections, and guarantee `DashboardChatPanel` renders clear gateway errors and resets loading state reliably.
**Branch:** development
**Updated:** 2026-12-11
**Revision:** Authorized new T1 fix round (`gas revisi`) after independent NEEDS_CHANGES findings: the gateway regression must cover 403, exact exhausted 401/403 mappings, fallback after 402/403, per-status sanitized requestDetails, and preservation of 429/5xx/400/404/422. T1 remains in-progress and requires independent re-review.
**Previous phase:** `.grimoire/plans/20261211-01-9router-db-import-and-prefix-routing.md` (`done`, committed at `ffaad32`)

## Open approval gates before execution

1. **Upstream `401`/`403` and `402` handling in `execute_gateway_chat` (`apps/server/src/api.rs`):**
   - When an upstream provider returns `401`/`403` (invalid/expired provider credentials) or `402` (quota exhausted), record the sanitized `requestDetails` row, try remaining fallback candidates in the combo first, and if all candidates fail return `502 Bad Gateway` for upstream `401`/`403` (`"upstream provider rejected credentials (<status>)"`) instead of forwarding raw HTTP `401` (which collides with local dashboard session auth). Keep `402` / other non-auth `4xx` surfaced clearly as non-`401` gateway errors.
2. **Non-looping `401` session guard in frontend clients (`chat.ts`, `session.ts`, `api-client.ts`):**
   - Only redirect `window.location.replace(APP_ROUTES.login)` on `401`/`denied` when `await getSession() === 'denied'`. When the local session cookie is still `'authenticated'`, surface the actual error message inside `playgroundError` / `StatusBanner` instead of triggering a login bounce-back refresh loop.

## Tasks

### [x] T1. Upstream Auth/Quota Fallback & Status Mapping (`apps/server/src/api.rs`) (revised)
- **Waits on:** Gate #1
- **Files:** `apps/server/src/api.rs`
- **Interface & Edge Cases:**
  - Record sanitized `requestDetails` for every rejected upstream candidate (`401`/`402`/`403`).
  - For upstream `401`, `402`, `403`: continue trying remaining combo candidates before failing.
  - If no candidate succeeds: map upstream `401`/`403` to `502 Bad Gateway` (`{ "error": "upstream provider rejected credentials (<status>)" }`), preserve `402` (`"upstream provider returned quota/payment error (402)"`), preserve `429` (`ApiError::Limited`) / `5xx` (`ApiError::BadGateway`), and preserve other `4xx` status codes (`400`/`404`/`422`).
- **Tests:** `api::tests::upstream_401_402_triggers_fallback_and_never_emits_local_401` in `apps/server/src/api.rs`.
- **Verify:** `cargo fmt --check && cargo test --workspace --offline --locked`

### [x] T2. Frontend Session-Verified Redirect Guard & Chat Submit Resilience (`frontend/web/src`)
- **Waits on:** Gate #2
- **Files:**
  - `frontend/web/src/features/dashboard/logic/chat.ts` (extract/check session via `getSession()` before redirecting to login; parse error text safely when `401` occurs while still authenticated)
  - `frontend/web/src/features/auth/logic/session.ts` (`submitChat`: verify `await getSession()` before redirecting on `401` / `denied`)
  - `frontend/web/src/lib/api-client.ts` (`apiRequest`: verify `await getSession()` before redirecting on `401` / `denied` so CSRF/origin/upstream `401` never bounces `/dashboard/* -> /dashboard/login -> /dashboard/chat`)
  - `frontend/web/src/features/dashboard/ui/DashboardChatPanel.svelte` (wrap `sendGatewayChatAction` in `try ... finally { sending = false; }` so UI never gets stuck submitting on unexpected errors)
- **Verify:** `npm --prefix frontend/web run check && npm --prefix frontend/web run build`

### [x] T3. Unit Tests, Full E2E Regression & Independent Review
- **Waits on:** T1, T2
- **Files:**
  - `frontend/web/tests/feature-logic.test.ts` (unit tests for `401` with active session vs expired session redirect guard)
  - `.grimoire/plans/20261211-02-fix-chat-redirect-loop-and-upstream-fallback.md`, `.grimoire/plans/20261211-01-9router-db-import-and-prefix-routing.md`, `.grimoire/progress.md`
- **Verify (sequential):**
  - `cargo fmt --check`
  - `cargo test --workspace --offline --locked`
  - `cargo test --workspace --features server/e2e-fixture --offline --locked`
  - `npm --prefix frontend/web run test:unit`
  - `npm --prefix frontend/web run check && npm --prefix frontend/web run build`
  - `npm --prefix frontend/web run test:e2e && npm --prefix frontend/web run test:e2e:production-auth && npm --prefix frontend/web run test:e2e:dashboard`
  - Independent `research` subagent review (`Verdict: APPROVED`)
