<!-- plan
status: approved
phase: 1 of 1
-->
# Plan: Rename Local Chat to Playground, Overview after login

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`. `Read first` paths are in that skill._

**Goal:** Users see "Playground" everywhere (label and URL), and land on Overview after login.
**Branch:** feat/local-chat-usage-tool (user asked to stay on this branch; goes into PR #49)
**Commits:** one per task (`P<n>: <summary>`), no push
**Approach:** New route `/dashboard/playground`; old `/dashboard/chat` stays as a tiny redirect page so bookmarks keep working. Rejected: keep `/dashboard/chat` (label and URL would differ).
**Assumptions:** Code names already say "playground"/"chat" internally (classes, `chat-state`, `/api/dashboard/chat/completions`); they stay. API paths do not change. Docs text is updated.
**Out of scope:** Renaming API endpoints, files, stores, or CSS classes.
**Security:** none: label and client routing only; auth guard of the dashboard shell covers the new route like the old one.
**Created:** 2026-12-28 11:30 (WIB)
**Updated:** 2026-12-28 11:30 (WIB)

## Tasks

### [ ] P1. Route `/dashboard/playground` + redirect from `/dashboard/chat` (native)

- Waits on: none
- Read first: references/code-rules.md
- Files:
  - frontend/web/src/lib/routes.ts (edit): `APP_ROUTES.playground = '/dashboard/playground'`, replace `chat` usages
  - frontend/web/src/routes/dashboard/playground/+page.svelte (new, moved from chat/)
  - frontend/web/src/routes/dashboard/chat/+page.svelte (edit): only `goto(APP_ROUTES.playground, { replaceState: true })` on mount
  - apps/server/src/routes.rs (edit): add `("/dashboard/playground", "dashboard/playground.html")`, keep chat entry
  - every `APP_ROUTES.chat` caller (nav in shell.ts, Overview link, login.ts handled in P3)
- Test: Rust route test (if one lists DASHBOARD_HTML_ROUTES) includes playground; e2e URLs `/dashboard/chat` -> `/dashboard/playground`
- Edge cases: open `/dashboard/chat` directly -> lands on `/dashboard/playground`; nav active state on playground
- Verify: `npm run check` 0 errors; `npm run build` emits dashboard/playground.html; `cargo test --lib` pass

### [ ] P2. Visible text "Local Chat" -> "Playground" (native)

- Waits on: P1
- Files: routes/+page.svelte, dashboard/playground/+page.svelte (title, h1), shell.ts nav, DashboardOverview.svelte link, ChatUsageAccessCard.svelte ("Playground access"), settings.ts toasts, privacy findings.ts + apps/server/src/features/privacy/findings_api.rs `NO_KEY_LABEL` ("No key / Playground") + its Rust test, e2e specs (headings, labels), docs (auth-flow, request-flow, privacy-firewall)
- Test: privacy_findings_tests asserts new label; e2e heading asserts 'Playground'
- Edge cases: stored findings rows keep old label? -> check if label is computed at read time (expected) or stored; if stored, note it, do not migrate
- Verify: `rg -i "local chat" frontend/web/src apps/server/src docs frontend/web/tests` -> 0 hits; check 0 errors; unit + Rust tests pass

### [ ] P3. Default after login -> Overview (native)

- Waits on: P1
- Files: frontend/web/src/features/auth/logic/login.ts:8,14 (`APP_ROUTES.dashboard`), 7 post-login URL asserts in 6 e2e specs (dashboard-management, production-auth, monitoring-persistence, live-usage-smoke, live-monitoring, live-monitoring-series)
- Test: e2e post-login asserts expect `/dashboard`
- Edge cases: already logged in visiting login page -> Overview
- Verify: `npm run check` 0 errors; unit tests pass; manual login lands on Overview

## Review focus

- Old `/dashboard/chat` bookmarks still work: covered by P1
- No "Local Chat" left in visible UI or API label: covered by P2
- Playwright not runnable while `make dev` holds port 20127: e2e edits are checked by `npm run check` only
