<!-- plan
status: done
phase: 2 of 4
-->
# Plan: Rust Backend Feature-First Refactor — Phase 2 (`shared/{outbound,stream,db_core,http}`)

_Approved by user (`gas`, `2026-12-11 15:52 WIB`)._
_Run or resume: read `references/plan-execute.md`._

**Goal:** Extract the remaining shared infrastructure slices (`shared/outbound/`, `shared/stream/`, `shared/db_core/`, `shared/http/`) into <= ~300-line files and <= ~50-line functions while preserving `server::{outbound,stream,db,api}::*` public paths and all runtime/security behavior.
**Branch:** development
**Previous phase:** `.grimoire/plans/20261211-03-rust-feature-first-phase1.md` (done)
**Approach:** Move `outbound` and `stream` into `shared/{outbound,stream}` with thin facades; extract `shared/db_core` (`Database` struct, pool/open/close, shared models/row helpers, migrations, legacy JSON import) and `shared/http` (`ApiError`, `Clock`, `ProductionState`, JSON extractors, `reauth`, `legacy_fixture`) so Phases 3–4 can slice vertical `features/` cleanly.
**Assumptions:** Feature-specific `impl Database` methods and feature HTTP handlers remain in `db.rs`/`api.rs` until Phases 3–4; `shared/db_core` exposes `pub(crate)` pool/helpers for both `db.rs` and upcoming `features/*/repo.rs`.
**Out of scope:** Moving feature-specific `db`/`api` handlers (Phases 3–4), `translate.rs` (Phase 4), or `apps/server/tests/*.rs`.
**Security:** Preserves SSRF IP pinning, redirect hop/header stripping, `HTTP CONNECT` proxy SSRF checks, stream size/timeout bounds, SQLite `0600`/WAL sidecar checks, and `reauth` + `ProductionState` limits; covered by `outbound::tests`, `stream::tests`, `db::tests`, `api::tests`, and `ssrf_transport`.
**Next phase:** Phase 3 (`features/{providers,proxy_pools,keys,models}`), Phase 4 (`features/{usage,settings,gateway}` + `main_tests.rs`).
**Created:** 2026-12-11 15:53 (WIB)
**Updated:** 2026-12-11 15:53 (WIB)

## Tasks

### [x] T1. Extract `shared/outbound/` from `outbound.rs`

- Waits on: none
- Files: `apps/server/src/shared/outbound/{mod.rs,dns.rs,http_client.rs,proxy.rs}` (new), `apps/server/src/shared/outbound/tests/{mod.rs,pinning_redirect_tests.rs,stream_proxy_tests.rs}` (new), `apps/server/src/shared/mod.rs` (edit), `apps/server/src/outbound.rs` (edit: thin facade)
- Interface: Preserve all `server::outbound::*` items including `#[cfg(test)]` `for_test_loopback_ports`.
- Test: `outbound::tests::*` + `tests/ssrf_transport.rs`.
- Edge cases: `#[cfg(test)]` loopback port hooks never leak to non-test builds; `Debug` redaction on `OutboundProxyConfig`/`OutboundRequest`/`OutboundResponse`.
- Verify: `cargo test -p server --offline --locked outbound::tests` -> all outbound unit tests pass, every file <= ~300 lines.

### [x] T2. Extract `shared/stream/` from `stream.rs`

- Waits on: T1
- Files: `apps/server/src/shared/stream/{mod.rs,aggregate.rs,tests.rs}` (new), `apps/server/src/shared/mod.rs` (edit), `apps/server/src/stream.rs` (edit: thin facade)
- Interface: Preserve all `server::stream::*` items.
- Test: `stream::tests::*`.
- Edge cases: Trailing EOF frame handling, bounded SSE line buffer, invalid UTF-8 rejection.
- Verify: `cargo test -p server --offline --locked stream::tests` -> all stream unit tests pass, every file <= ~300 lines.

### [x] T3. Extract `shared/db_core/` foundation from `db.rs`

- Waits on: T1, T2
- Files: `apps/server/src/shared/db_core/{mod.rs,models.rs,migrations.rs,legacy_import.rs}` (new), `apps/server/src/shared/mod.rs` (edit), `apps/server/src/db.rs` (edit: re-export core & keep feature methods pending Phases 3–4)
- Interface: Preserve all `server::db::*` public items; expose `pub(crate)` pool/path/row helpers on `Database`.
- Test: `db::tests::*` + `tests/persistence_permissions.rs`.
- Edge cases: `MigrationFailpoint`, SQLite WAL/SHM `0600` sidecar mode enforcement, legacy `db.json` atomic import.
- Verify: `cargo test -p server --offline --locked db::tests` -> all db unit tests pass, new `shared/db_core/*.rs` files <= ~300 lines.

### [x] T4. Extract `shared/http/` foundation from `api.rs` & Verify Full Phase 2

- Waits on: T3
- Files: `apps/server/src/shared/http/{mod.rs,clock.rs,state.rs,extractors.rs,reauth.rs,legacy_fixture.rs}` (new), `apps/server/src/shared/mod.rs` (edit), `apps/server/src/api.rs` (edit: import & re-export `shared/http`)
- Interface: Preserve all `server::api::*` items (`SystemClock`, `ManualClock`, `REAUTH_PASSWORD_HEADER`, `production_router*`, `e2e_fixture_router`, `router`).
- Test: Full Rust workspace suites (`default` and `server/e2e-fixture`).
- Edge cases: `#[cfg(any(test, feature = "e2e-fixture"))]` `for_test_outbound` and `#[cfg(feature = "e2e-fixture")]` `e2e_fixture_router` gates stay exact.
- Verify: `cargo fmt --check && cargo test --workspace --offline --locked && cargo test --workspace --features server/e2e-fixture --offline --locked` -> all tests pass.

## Review focus

- `shared/outbound/http_client.rs` and `shared/db_core/legacy_import.rs` decomposed into <= ~50-line functions with shallow nesting (<= ~3 levels).
- All `#[cfg(test)]` and `#[cfg(feature = "e2e-fixture")]` gates preserved identically.
