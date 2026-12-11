<!-- plan
status: done
phase: 1 of 4
-->
# Plan: Rust Backend Feature-First Refactor — Phase 1 (`shared/{security,keys,storage}` & `features/auth`)

_Approved by user (`plannya sudah sesuai kerjainnya pake feature first ya kaya frontendnya`, `2026-12-11 15:16 WIB`)._
_Run or resume: read `references/plan-execute.md`._

**Goal:** Establish the feature-first Rust backend layout (`shared/` + `features/`) mirroring `frontend/web/src/`, splitting `security.rs`, `keys.rs`, `storage.rs`, and `auth.rs` into focused <= ~300-line files and <= ~50-line functions while preserving every `server::*` public path and runtime behavior.
**Branch:** development
**Approach:** Directory-module split under `apps/server/src/shared/` and `apps/server/src/features/` with thin backward-compatible re-export facades (`security.rs`, `keys.rs`, `storage.rs`, `auth.rs`) — zero breaking changes to `main.rs`, `provision_test_auth.rs`, or `apps/server/tests/*.rs`. Rejected: breaking `server::*` paths (high churn) or file-only splits without function decomposition (violates MUST 12).
**Assumptions:** `apps/server/tests/*.rs` remain untouched unless requested; no `rustfmt.toml` or `clippy.toml` exists so Grimoire MUST 12 defaults (~300 lines/file, ~50 lines/function, <= ~3 nesting levels) govern.
**Out of scope:** Behavior or API changes, new Cargo dependencies, `apps/server/tests/*.rs` splitting, and Phases 2–4 (`outbound`/`stream`/`translate`, `db`, `api`).
**Security:** Preserves SSRF IP/URL guards, private file `0700`/`0600` & symlink checks, `KeyMaterial` zeroization & AES-GCM sealing, secret-preserving JSON updates, and PBKDF2/session/CSRF/cookie invariants; covered by existing unit + integration suites in T1–T4.
**Next phase:** Phase 2 (`shared/{outbound,stream,db_core,http}`), Phase 3 (`features/{providers,proxy_pools,keys,models}`), Phase 4 (`features/{usage,settings,gateway}` + `main` tests).
**Created:** 2026-12-11 15:17 (WIB)
**Updated:** 2026-12-11 15:52 (WIB)

## Tasks

### [x] T1. Extract `shared/security/` from `security.rs`

- Waits on: none
- Files: `apps/server/src/shared/mod.rs` (new), `apps/server/src/shared/security/{mod.rs,redaction.rs,ssrf.rs,fs_private.rs}` (new), `apps/server/src/shared/security/tests/{mod.rs,ssrf_tests.rs,fs_tests.rs,crypto_tests.rs}` (new), `apps/server/src/security.rs` (edit: thin facade), `apps/server/src/lib.rs` (edit)
- Interface: Preserve all public types/functions/consts on `server::security::*`.
- Test: `security::tests::*`: existing SSRF, private filesystem, redaction, and `SecretEnvelope` unit tests pass.
- Edge cases: `#[cfg(unix)]` vs non-unix file permission helpers compile cleanly; no file > ~300 lines and no function > ~50 lines.
- Verify: `cargo test -p server --offline --locked security::tests` -> all security unit tests pass.

### [x] T2. Extract `shared/keys/` from `keys.rs`

- Waits on: T1
- Files: `apps/server/src/shared/keys/{mod.rs,providers.rs,tests.rs}` (new), `apps/server/src/keys.rs` (edit: thin facade)
- Interface: Preserve all public items on `server::keys::*`.
- Test: `keys::tests::*`: key provisioning, sealing/opening, rotation, and zeroize/debug redaction tests pass.
- Edge cases: `Drop` zeroization and `Debug` redaction on `KeyMaterial` / providers remain identical.
- Verify: `cargo test -p server --offline --locked keys::tests` -> all keys unit tests pass.

### [x] T3. Extract `shared/storage/` from `storage.rs`

- Waits on: T1, T2
- Files: `apps/server/src/shared/storage/{mod.rs,json_secrets.rs,backup.rs}` (new), `apps/server/src/shared/storage/tests/{mod.rs,credentials_tests.rs,backup_json_tests.rs}` (new), `apps/server/src/storage.rs` (edit: thin facade)
- Interface: Preserve all public items on `server::storage::*` (including `BackupFailpoint` and `seal_preserving_sensitive_json_fields`).
- Test: `storage::tests::*`: credential sealing, secret preservation on partial update, and atomic backup/failpoint tests pass.
- Edge cases: `#[cfg(test)]` `BackupFailpoint` hooks and `#[cfg(unix)]`/`#[cfg(not(unix))]` `sync_parent_directory` stay intact.
- Verify: `cargo test -p server --offline --locked storage::tests` -> all storage unit tests pass.

### [x] T4. Extract `features/auth/` from `auth.rs` & Verify Full Phase 1

- Waits on: T1
- Files: `apps/server/src/features/mod.rs` (new), `apps/server/src/features/auth/{mod.rs,config.rs,tokens.rs}` (new), `apps/server/src/features/auth/tests/{mod.rs,config_tests.rs,session_tests.rs,cookie_tests.rs}` (new), `apps/server/src/auth.rs` (edit: thin facade), `apps/server/src/lib.rs` (edit)
- Interface: Preserve all public items on `server::auth::*` (`AuthConfig`, `CookieTransport`, `SessionCodec`, `RefreshCodec`, `CsrfToken`, constants).
- Test: `auth::tests::*` + full Rust workspace test suites (`default` and `server/e2e-fixture`).
- Edge cases: `#[cfg(test)]` `encode_for_test` and `#[cfg(unix)]`/`#[cfg(not(unix))]` `open_config_file` preserve exact visibility and behavior.
- Verify: `cargo fmt --check && cargo test --workspace --offline --locked && cargo test --workspace --features server/e2e-fixture --offline --locked` -> all tests pass, every file in `shared/{security,keys,storage}` and `features/auth` <= ~300 lines.

## Review focus

- Feature-first module boundaries and `pub use` re-exports preserve `server::*` public API without breaking `main.rs`, `provision_test_auth.rs`, or `apps/server/tests/*.rs`.
- Decomposed functions in `security`, `storage/json_secrets.rs`, `storage/backup.rs`, and `auth` stay <= ~50 lines with shallow nesting (<= ~3 levels) and zero duplicated logic.

## Later phases

- Phase 2: Extract `shared/outbound/`, `shared/stream/`, `shared/db_core/`, and `shared/http/` foundation slices.
- Phase 3: Extract vertical `features/providers/`, `features/proxy_pools/`, `features/keys/`, and `features/models/` (handlers + DB repos + tests).
- Phase 4: Extract vertical `features/usage/`, `features/settings/`, `features/gateway/` (including `translate/`), plus `main_tests.rs`.
