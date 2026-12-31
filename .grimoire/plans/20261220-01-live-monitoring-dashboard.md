<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Live Monitoring Dashboard (Overview, Live Inspector, System Health)

_Run or resume: read `references/plan-execute.md`._

**Goal:** Implement the approved `mockup/live-monitoring/` design as a real authenticated `/dashboard/live-monitoring` page backed by metadata-only gateway telemetry and SSE streaming so operators can observe active streams, inspect request routing/context/loop signals, and check gateway health in real time.
**Branch:** `feat/live-monitoring-dashboard`
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Extend the existing `UsageLiveTracker` + `sse_broadcast_response` + `authenticate_production` infrastructure with a bounded in-memory monitoring collector and a dedicated `GET /api/monitoring/stream` SSE endpoint, plus a new feature-sliced SvelteKit module under `frontend/web/src/features/live-monitoring/`. Rejected: polling DB `requestDetails` (misses in-flight TTFT/streaming progress and adds write load); adding `sysinfo` crate (approval-gated new dependency when stdlib/OS probes cover process health).
**Assumptions:** No new Cargo or npm dependencies; safe API key labels come from `api_key_name` (never raw secrets); `contextBreakdown` uses deterministic `chars/4` integer estimates computed at ingress before discarding prompt text; `contextWindowMax` comes from a compact built-in model map (`null` when unknown); `agentLoop` uses SHA-256 fingerprints (`ring::digest::SHA256`, already in `Cargo.toml`) in a bounded ring buffer with zero stored prompt content; System Health reports real process uptime/DB size/RSS/active connections and marks unavailable host NIC counters `null` on unsupported OSes instead of faking values; `mockup/live-monitoring/` stays untouched as visual reference.
**Out of scope:** Prompt/tool-payload logging or storage, raw API key display, DB schema migrations, host-wide NIC metrics via `sysinfo`, alert notifications/webhooks, modifying existing `/api/usage/stream` payload shape.
**Security:**
- Unauthenticated SSE access or leaked session cookie: `monitoring_stream_route` gates on `authenticate_production` and `clear_cookie_on_denied` (401 fail-closed): covered by T3.
- Secret/prompt leakage into SSE frames or browser memory: collector stores only allowlisted metadata, byte counts, integer token estimates, and SHA-256 fingerprints; tests assert zero prompt/key substrings in serialized snapshots: covered by T1, T2, T3.
- Unbounded memory or SSE DoS from high request volume: fixed-size ring buffers (active + recent requests, concurrency buckets, loop fingerprints) + 25s `: ping` keepalive + broadcast lag recovery: covered by T1, T3.
**Created:** 2026-12-20 09:26 (+07:00)
**Updated:** 2026-12-31 WIB (audited against development: merged via PR #28 `08a49b1`, refined in PR #45 `af03447`)

## Tasks

### [x] T1. Bounded in-memory monitoring collector, token estimator, and loop detector

- Waits on: none
- Files: `apps/server/src/shared/http/monitoring.rs` (new), `apps/server/src/shared/http/mod.rs` (edit), `apps/server/src/shared/http/state.rs` (edit), `apps/server/src/features/monitoring/mod.rs` (new), `apps/server/src/features/monitoring/health.rs` (new), `apps/server/src/features/mod.rs` (edit)
- Interface: `MonitoringTracker` on `ProductionState` (bounded ring: `MAX_RECENT_REQUESTS = 100`, `CONCURRENCY_BUCKET_SECS = 5`, `MAX_BUCKETS = 180` for 15m window, `MAX_LOOP_FINGERPRINTS = 256`); `MonitoringSnapshot { serverTimeMs, windowBuckets, activeRequests, recentRequests, metrics, health }`; `estimate_context_breakdown(&Value) -> ContextBreakdown { system, history, tools, results, input, total, contextWindowMax }` (integers only); `detect_agent_loop(&ApiKeyLabel, &model, &Value) -> LoopSignal { level: "normal"|"warn"|"danger", repeats, note }` using `ring::digest::SHA256`; `sample_gateway_health(started: Instant, db_path: Option<&Path>, active_count: usize, sse_count: usize) -> GatewayHealth`.
- Test: `monitoring_tests`: asserts zero raw prompt text or `sk-` secrets in `MonitoringSnapshot` JSON; exact `chars/4` bucket math without panicking on empty/non-array `messages`; loop escalation `0 -> normal`, `2 -> warn`, `3+ -> danger`; ring buffer eviction caps at `MAX_RECENT_REQUESTS` & `MAX_BUCKETS`; health returns valid uptime/DB size and graceful `null` when probe unavailable.
- Edge cases:
  - Empty/malformed `request_body` or missing `messages`/`tools`: zeroed breakdown, no panic (test: `monitoring_tests`).
  - Unknown model name: `contextWindowMax: null` (never invents a cap) (test: `monitoring_tests`).
  - Dropped/cancelled request mid-stream: RAII guard marks stage `cancelled`/`error` and removes from active list (test: `monitoring_tests`).
  - Clock skew or concurrent `begin`/`complete` across threads: mutex-guarded state, `unwrap_or_else(|e| e.into_inner())` (test: `monitoring_tests`).
- Approved revision (2026-12-20): First add and run failing regression tests showing arbitrary input metadata can reach active and recent snapshots and explicit completion of an overflow guard can mutate recent history. Replace free-form collector ingress with field-specific validated types and controlled statuses/stages; test rejection of arbitrary text without credential markers in both snapshot states. Rejected guards are no-ops on explicit completion or drop (no null, no eviction, no effect on gateway execution). Keep lifecycle integration in T2 and health snapshot/startup `Instant` in T3.
- Verify: record the failing regression run, then `cargo fmt --all -- --check`, `cargo test --workspace --lib monitoring --offline --locked`, and independent review. All new modules remain <= 300 lines.

### [x] T2. Wire gateway lifecycle hooks into `MonitoringTracker`

- Waits on: T1
- Files: `apps/server/src/features/gateway/executor.rs` (edit), `apps/server/src/features/gateway/executor_io.rs` (edit), `apps/server/src/features/gateway/streaming.rs` (edit)
- Interface: Record real stages (`received`, `routing`, `attempt` / `fallback` with sanitized reason, `first_token` TTFT ms, `streaming`/`completed`/`error`) plus `clientHint` (sanitized user-agent product only, max 32 chars), `apiKeyLabel` (`api_key_name` or `"anonymous"`), request header+body bytes, streamed response bytes/chunks/output tokens, and live `tok/s` without altering existing gateway HTTP responses or `/api/usage/stream`.
- Test: `gateway_monitoring_hooks`: integration test running non-streaming, fallback (retry -> second provider), and streaming requests; verifies `Routing journey` stages, TTFT > 0, byte counts, chunk count, and zero secret/prompt leakage in `MonitoringTracker::snapshot()`.
- Edge cases:
  - Upstream 401/429 triggering fallback: records warning `attempt` stage with sanitized reason and transitions cleanly to fallback provider (test: `gateway_monitoring_hooks`).
  - Client disconnects mid-SSE stream: guard finalizes cleanly on `Drop`, active count returns to 0 (test: `gateway_monitoring_hooks`).
  - Request with no API key (`require_login=false` / dashboard chat): uses `"dashboard"` / `"anonymous"` label (test: `gateway_monitoring_hooks`).
- Verify: `cargo test --workspace --offline --locked` -> all Rust tests pass (zero regressions in existing gateway/usage tests).

### [x] T3. Authenticated `GET /api/monitoring/stream` SSE endpoint & route wiring

- Waits on: T1
- Files: `apps/server/src/features/monitoring/stream.rs` (new), `apps/server/src/routes.rs` (edit), `apps/server/src/api.rs` (edit), `apps/server/src/lib.rs` (edit, if re-export needed), `apps/server/src/api_tests/monitoring_stream_tests.rs` (new)
- Interface: `routes::MONITORING_STREAM = "/api/monitoring/stream"` + `DASHBOARD_HTML_ROUTES` entry `("/dashboard/live-monitoring", "dashboard/live-monitoring.html")`; `monitoring_stream_route` checks `authenticate_production` (401 + `clear_cookie_on_denied`), reuses `sse_broadcast_response`, emits initial `MonitoringSnapshot` + coalesced updates (min 500ms interval or on state change) + 25s `: ping` keepalive; tracks active SSE client count.
- Test: `monitoring_stream_tests`: unauthenticated -> `401`; authenticated -> `200 text/event-stream` with valid initial JSON snapshot containing all top-level keys and zero prompt/`sk-` fields; lag/close handled cleanly.
- Edge cases:
  - Missing/expired session cookie: `401` and cookie cleared (test: `monitoring_stream_tests`).
  - Burst of rapid gateway updates: throttled coalescing prevents flooding SSE clients (test: `monitoring_stream_tests`).
  - Route table uniqueness test (`centralized_route_tables_have_unique_leading_slash_paths`): passes with new HTML route.
- Verify: `cargo test --workspace --offline --locked` -> all Rust tests including `monitoring_stream_tests` pass.

### [x] T4. Design tokens, routes, nav entry, and pure frontend monitoring state/helpers

- Waits on: T3
- Files: `DESIGN.md` (edit), `frontend/web/src/lib/routes.ts` (edit), `frontend/web/src/features/dashboard/logic/shell.ts` (edit), `frontend/web/src/features/dashboard/components/DashboardShell.svelte` (edit), `frontend/web/src/features/live-monitoring/logic/types.ts` (new), `frontend/web/src/features/live-monitoring/logic/monitoring-pure.ts` (new), `frontend/web/src/features/live-monitoring/services/monitoring-stream.ts` (new), `frontend/web/src/features/live-monitoring/state/monitoring.svelte.ts` (new), `frontend/web/tests/live-monitoring.test.ts` (new), `frontend/web/package.json` (edit `test:unit`)
- Interface: Follow `DESIGN.md` `--rx-*` tokens (document `--rx-warning: #f6c86b` and `--rx-purple: #c49bff` only if missing); add `APP_ROUTES.liveMonitoring = '/dashboard/live-monitoring'`, `API_ROUTES.monitoringStream = '/api/monitoring/stream'`, nav item in `DashboardShell` (`Activity`/`Radar` from `@lucide/svelte`); pure functions for stepped SVG paths (`steppedPath`), smooth sparkline paths (`smoothPath`), clock X-axis labels (no minus signs), bytes/duration formatting, safe filter matching (`search`, `provider`, `apiKeyLabel`, `status`/`loop`), and `EventSource` SSE client with pause/resume + reconnect backoff.
- Test: `tests/live-monitoring.test.ts` (`node --experimental-strip-types --test`): verifies `steppedPath` (`M ... H ... V ...`, no overshoot), clock labels never contain `-`, filter combinations & empty-state behavior, `contextWindowMax === null` renders `"Unknown"`, null byte/duration helpers render `"Unknown"`, and `EventSource` pause/resume preserves snapshot.
- Edge cases:
  - Ruling: null byte/duration values and null `contextWindowMax` use `Unknown`; `Unavailable` is reserved for unsupported host/system metrics.
  - Unknown `contextWindowMax` (`null`) or empty `windowBuckets`: renders empty/zeroed chart state with no `NaN` coordinates (test: `live-monitoring.test.ts`).
  - SSE disconnect / 401 session denied: shows error status banner with `confirmSessionDenied` redirect check (matching existing `auth-api.ts` pattern).
  - Reduced motion (`prefers-reduced-motion: reduce`): defaults live updates to paused cleanly.
- Verify: `npm --prefix frontend/web run test:unit && npm --prefix frontend/web run check` -> all unit tests pass, 0 errors/warnings.

### [x] T5. SvelteKit `/dashboard/live-monitoring` UI matching approved mockup

- Waits on: T4
- Files: `frontend/web/src/routes/dashboard/live-monitoring/+page.svelte` (new), `frontend/web/src/features/live-monitoring/ui/LiveMonitoringPage.svelte` (new), `frontend/web/src/features/live-monitoring/ui/LiveMonitoringPage.css` (new), `frontend/web/src/features/live-monitoring/ui/ActiveStreamsChart.svelte` (new), `frontend/web/src/features/live-monitoring/ui/LiveInspectorPanel.svelte` (new), `frontend/web/src/features/live-monitoring/ui/SystemHealthPanel.svelte` (new), `frontend/web/src/features/live-monitoring/ui/CardInfoButton.svelte` (new)
- Interface: Pixel-faithful port of `mockup/live-monitoring/` using zero `<style>` tags / zero inline `style=""` (strict CSP compatibility for `write-csp-hashes.mjs`):
  - **Overview tab**: `1m | 5m | 15m` window toggle, stepped `Active streams` SVG chart with clock X-axis, subtle area fills, legend toggles, floating SVG tooltip, click-to-pin model detail drawer with `Inspect` jump + `Clear`/`Escape`, `Active requests` with quick filters (`Provider`, `Key`, `Status`, `Reset`), 7 compact metric cards.
  - **Live Inspector tab (Option A)**: Left `Requests` rail with inline `Search` (focus preserved on live updates), `Provider`/`Key`/`Status` selects, conditional `Reset`, hidden scrollbar (`scrollbar-width: none`) with exact top/bottom height alignment matching `.trace-panel` on desktop (`height: 0; min-height: 100%`) and stacked on mobile (`<=860px`). Right `.trace-panel`: header + inline `Request details` meta row, conditional `Watch`/`Suspected loop` alert banner, 2-column body (left hero `Routing journey` trace, right `Context window` + `Context breakdown` with equal-width `viewBox="0 0 320 ..."` `preserveAspectRatio="none"` bars, `Traffic I/O`, `Agent loop detection`).
  - **System Health tab**: smooth SVG sparklines (`CPU`, `RAM`, `Network`) with area gradient, dashed grid, latest dot, matching Y-axis scale; `Gateway details` & `Processes` cards (showing `"Unavailable"` where OS metric is `null`).
  - **Shared `CardInfoButton`**: Lucide `Info` icon (`15px`), `44px×44px` touch target, in-flow header slot, keyboard `Enter`/`Space`/`Escape`, unclipped popover.
- Test: Svelte component typecheck + static prerender build with CSP hash generation.
- Edge cases:
  - 0 active/filtered requests: renders actionable empty state with `Reset filters` button.
  - Unknown `contextWindowMax` or `null` host NIC metric: shows graceful fallback label (`Unknown` / `Unavailable`) without broken SVG bars.
  - Mobile `375px` viewport: inputs use `16px` font, zero horizontal overflow across all 3 tabs and pinned chart drawer.
- Verify: `npm --prefix frontend/web run check && npm --prefix frontend/web run build` -> 0 errors/warnings and `dashboard/live-monitoring.html` prerendered with valid CSP hashes.

### [x] T6. Playwright E2E tests, visual check (`375px` & `1440px`), and docs update

- Waits on: T2, T5
- Files: `frontend/web/tests/live-monitoring.spec.ts` (new), `README.md` (edit, mention `/dashboard/live-monitoring` route if routes list exists)
- Interface: Playwright fixture/E2E tests verifying authenticated SSE render, stepped chart clock X-axis (no minus signs), floating tooltip, click-to-pin + `Inspect` jump, Option A rail alignment + hidden scrollbar + matching bar widths, inline filters keeping `#ins-search` focus across SSE updates, `CardInfoButton` keyboard/in-flow non-overlap, pause/resume, `System Health` tab, zero console/CSP errors, and `375px`/`1440px` horizontal overflow checks.
- Test: `live-monitoring.spec.ts` + full Rust/frontend suites.
- Edge cases:
  - Live SSE tick arrives while user types in search box: input keeps focus and filtered list updates cleanly.
  - Pinned chart snapshot stays pinned until `Clear`, re-click, or `Escape`.
- Verify: `cargo fmt --check && cargo test --workspace --offline --locked && cargo test --workspace --features server/e2e-fixture --offline --locked && npm --prefix frontend/web run test:unit && npm --prefix frontend/web run check && npm --prefix frontend/web run build && npm --prefix frontend/web run test:e2e` -> all pass; visually inspect captured `375px` and `1440px` screenshots for all 3 tabs.

## Review focus

- Zero prompt/tool-payload/API-key-secret leakage in `MonitoringTracker` snapshots, SSE frames, or DOM: covered by T1, T2, T3.
- Strict CSP compatibility (zero inline `<style>` or `style=""`, valid `write-csp-hashes.mjs` build output): covered by T5, T6.
- File-size discipline (`<= 300` lines per Rust/TS/Svelte module; split cleanly by job): covered by T1–T5.
- Desktop (`1440px`) exact rail alignment, hidden scrollbar, equal-width `Context window` & `Context breakdown` bars, and `375px` mobile zero overflow: covered by T5, T6.
- Real OS health probes never fabricate fake numbers when unavailable (e.g. macOS vs Linux container): covered by T1, T5.
