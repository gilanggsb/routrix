<!-- plan
status: done
phase: 1 of 1
-->
# Plan: P10 Centralize Route Paths, API Endpoints & Shared Constants

**Goal:** Eliminate duplicated route paths, API endpoint strings, and shared placeholders across the frontend (`frontend/web/src`) and backend (`apps/server/src`) into dedicated single-source-of-truth modules without altering runtime behavior or breaking any test/E2E contract.
**Branch:** feat/initial-skeleton
**Previous phase:** `.grimoire/plans/20261210-06-core-production-polish-and-chat-playground.md` (`done`, committed at `31b8f6a`)

## Tasks

### [x] T1. Centralize Frontend Routes & API Endpoints (`frontend/web/src/lib/routes.ts`)
- Create pure TS module `frontend/web/src/lib/routes.ts` exporting `APP_ROUTES`, `API_ROUTES`, and `AUTH_HEADERS` (no runtime side-effects, compatible with `node --test` strip-types).
- Migrate `lib/api-client.ts`, `features/**/services/*.ts`, `features/**/logic/*.ts`, `DashboardChatPanel.svelte` (reusing `DASHBOARD_NAV_ITEMS` filtered by `APP_ROUTES.chat`), and `DashboardOverview.svelte` to consume `APP_ROUTES` / `API_ROUTES` / `AUTH_HEADERS`.

### [x] T2. Centralize Backend Routes & `REDACTED` Constant (`apps/server/src`)
- Create `apps/server/src/routes.rs` (exported via `lib.rs`) defining all `/api/*`, `/v1*`, `/v1beta/*`, `/health`, `V1_ADVERTISED_ENDPOINTS`, and `DASHBOARD_HTML_ROUTES`.
- Export `pub const REDACTED: &str = "[REDACTED]";` from `apps/server/src/security.rs` and reuse it across `storage.rs`, `db.rs`, `keys.rs`, `auth.rs`, `api.rs`, and `outbound.rs`.
- Wire `api.rs` (`production_router_from_state`, `fixture_router`, `execute_gateway_chat` endpoint labels, `v1_root_route`) and `main.rs` (`HEALTH`, `DASHBOARD_HTML_ROUTES`) to `server::routes`.

### [x] T3. Unit Tests, Verification & Independent Review
- Add unit tests for `APP_ROUTES` and `API_ROUTES` (including URL encoding in dynamic builders) in `frontend/web/tests/feature-logic.test.ts`.
- Run `cargo fmt --check`, `cargo test --workspace --offline --locked`, `cargo test --workspace --features server/e2e-fixture --offline --locked`, `npm --prefix frontend/web run test:unit`, `npm --prefix frontend/web run check && npm --prefix frontend/web run build`, and Playwright suites (`test:e2e`, `test:e2e:production-auth`, `test:e2e:dashboard`), plus independent `research` subagent review (`APPROVED`).
