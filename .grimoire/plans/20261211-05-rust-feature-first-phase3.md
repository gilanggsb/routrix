<!-- plan
status: done
phase: 3 of 4
-->
# Plan: Rust Backend Feature-First Refactor — Phase 3 (`features/{providers,proxy_pools,keys,models}`)

_Approved by user (`gas`, `2026-12-11 16:28 WIB`)._

**Goal:** Extract the first four vertical domain slices (`features/providers/`, `features/proxy_pools/`, `features/keys/`, `features/models/`) from `db.rs` and `api.rs` into `<= ~300`-line files and `<= ~50`-line functions while preserving `server::{db,api}::*` public paths and 100% of security and compatibility contracts.
**Branch:** development
**Previous phase:** `.grimoire/plans/20261211-04-rust-feature-first-phase2.md` (done)
**Next phase:** Phase 4 (`features/{usage,settings,gateway}` + `translate/` split + `main_tests.rs`).

## Tasks

### [x] T1. Extract `features/providers/` from `db.rs` & `api.rs`

- Files: `apps/server/src/features/providers/{mod.rs,repo.rs,legacy_9router.rs,handlers.rs,node_handlers.rs}` (new), `features/mod.rs`, `db.rs`, `api.rs`, `shared/db_core/legacy_import.rs` (update imports)
- Verify: `cargo check --workspace --tests` cleanly resolves provider connections, provider nodes, and SSRF URL checks.

### [x] T2. Extract `features/proxy_pools/` from `db.rs` & `api.rs`

- Files: `apps/server/src/features/proxy_pools/{mod.rs,repo.rs,handlers.rs}` (new), `features/mod.rs`, `db.rs`, `api.rs`, `shared/db_core/legacy_import.rs`
- Verify: `cargo check --workspace --tests` cleanly resolves proxy pool CRUD, active proxy selection, and `/api/proxy-pools/{id}/test`.

### [x] T3. Extract `features/keys/` from `db.rs` & `api.rs`

- Files: `apps/server/src/features/keys/{mod.rs,repo.rs,handlers.rs}` (new), `features/mod.rs`, `db.rs`, `api.rs`, `shared/db_core/legacy_import.rs`
- Verify: `cargo check --workspace --tests` cleanly resolves `/api/keys*`, `/api/api-keys*`, and `resolve_api_key_for_request`.

### [x] T4. Extract `features/models/` from `db.rs` & `api.rs`

- Files: `apps/server/src/features/models/{mod.rs,repo.rs,handlers.rs}` (new), `features/mod.rs`, `db.rs`, `api.rs`, `shared/db_core/legacy_import.rs`
- Verify: `cargo test --workspace --offline --locked` and `cargo test --workspace --features server/e2e-fixture --offline --locked` pass 100%, and every new file is `<= ~300` lines.
