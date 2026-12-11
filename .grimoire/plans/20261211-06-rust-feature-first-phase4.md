<!-- plan
status: done
phase: 4 of 4
-->
# Plan: Rust Backend Feature-First Refactor — Phase 4 (`usage`, `settings`, `auth` handlers, `gateway` + `translate/`, test splits)

_Approved by user (`/goal gas kerjain semua`, `2026-12-11 16:56 WIB`)._

**Goal:** Complete the Rust backend feature-first refactor so every `.rs` file in `apps/server/src/` is `<= ~300` lines, every new/extracted function is `<= ~50` lines with `<= ~3` nesting, all public `server::*` module paths remain intact, and 100% of unit and integration tests pass.
**Branch:** development
**Previous phase:** `.grimoire/plans/20261211-05-rust-feature-first-phase3.md` (done)

## Tasks

### [x] T1. Extract `features/usage/` from `db.rs` & `api.rs`
### [x] T2. Extract `features/settings/` from `db.rs` & `api.rs` + split `db::tests`
### [x] T3. Extract `features/auth/` HTTP handlers from `api.rs`
### [x] T4. Extract `features/gateway/` & split `translate.rs` into `features/gateway/translate/`
### [x] T5. Slim `api.rs` & `main.rs`, split remaining test modules, audit `<= 300` lines across all `.rs`, and verify full Rust suites
