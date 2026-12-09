<!-- plan
status: completed
phase: 1 of 1
-->
# Plan: P2 Durable Persistence, Keys, Migrations, and Backup

_Run or resume: read the Grimoire plan execution guidance._

**Goal:** Replace the synthetic in-memory storage contract with real SQLite + SQLx durable persistence, external key management, schema v2 migrations, restrictive `0700`/`0600` file permissions, fsync-consistent live backup/restore, and CLI/password re-authenticated DB export/import routes.
**Branch:** feat/initial-skeleton
**Approach:** Incremental persistence layer behind repository traits in `apps/server` using `sqlx` (`sqlite`) with explicit transactions, `SecretEnvelope` AES-256-GCM at-rest encryption keyed by an external key provider (never stored in SQLite or repo), and fail-closed startup/import validation. Preserve the historical SQLite v2 schema and migration contract while enforcing T0.4, T0.5, T0.6, and T0.8 security policies.
**Previous phase:** `.grimoire/plans/20261208-02-production-trust-boundary.md` (committed at `3539048`)
**Created:** 2026-12-09 (WIB)
**Updated:** 2026-12-09 (WIB)

## Open approval gates before execution

1. **Cargo dependency & `Cargo.lock` resolution (T0.3):** `apps/server/Cargo.toml` currently declares `sqlx = { version = "0.9.1", default-features = false, features = ["runtime-tokio"] }`, and `Cargo.lock` contains no `*sqlite*` crates (`sqlx-sqlite` / `libsqlite3-sys` are absent). User authorization is required to enable `sqlx` `sqlite` (and any zeroize/sqlx feature) and run online Cargo lockfile resolution before `--offline --locked` validation resumes.
2. **External key provider contract (T0.5 §4.2):** Confirm the approved production external key source (recommended: explicit `--key-file <path>` with `0600` & symlink rejection alongside `--auth-config`, plus injected trait for tests; no host env/secret auto-discovery).
3. **DB export format choice (T0.5 §4.3):** Confirm whether `GET /api/settings/database` exports `encrypted-envelope` (secrets sealed to external key; recommended for lossless backup/restore) or `redacted` (secrets stripped/masked), and approve the documented deviation from historical plaintext DB export.
4. **Legacy-file & permission edge cases (T0.8 §6):** Confirm startup behavior for pre-existing DB/backup files with permissive modes (fail-closed vs explicit tighten), SQLite WAL/SHM `0600` enforcement, and whether non-Unix permission semantics are documented-only on this macOS host.

## Out of scope

- Outbound provider HTTP transport, redirect-following client, and resolver-to-connect SSRF pinning (P3).
- Real LLM provider chat execution, SSE streaming/cancellation, durable alias route migration (`PUT /api/models` vs `/api/models/alias`) (P4).
- Historical 176-route parity corpus and cutover readiness review (P5).

## Tasks

### [x] T1. SQLite/SQLx pool, Schema v2 migrations, and legacy JSON import

- Waits on: approval gates #1 and #4
- Files: `apps/server/Cargo.toml`, `Cargo.lock`, `apps/server/src/db.rs` (new) or `apps/server/src/db/` module + `apps/server/src/lib.rs`
- Interface:
  - `Database::open(data_dir, key_provider)` creates `data_dir` (`0700`), `data_dir/db` (`0700`), and `data.sqlite` (+ WAL/SHM `0600` via `create_new_private_file` / restrictive helpers in `security.rs`), rejecting symlinks along all path components.
  - Configures SQLite pragmas: `journal_mode = WAL`, `synchronous = NORMAL`, `foreign_keys = ON`, `busy_timeout`.
  - Transactional versioned migration runner creating `_meta` (`SCHEMA_VERSION = 2`) and Schema v2 tables per `audit/DATABASE_MIGRATION.md`: `settings`, `providerConnections`, `providerNodes`, `proxyPools`, `apiKeys`, `combos`, `kv`, `usageHistory`, `usageDaily`, `requestDetails`.
  - Pre-schema atomic backup before mutating an older schema version; one-time legacy JSON import (`db.json`, `usage.json`, `disabledModels.json`, `request-details.json`) inside a transaction with per-collection row-count assertions, `.migrated-from-json` marker, and rollback-on-mismatch.
- Test:
  - Fresh DB init creates `0700`/`0600` paths and exact v2 tables/indexes.
  - Forward migration from v1/partial state creates pre-schema backup and preserves/rolls back on injected mid-migration failure.
  - Legacy JSON import succeeds atomically with row-count verification and rolls back completely when row counts mismatch.
  - Symlink target/ancestor at DB/backup path fails closed without touching link targets.
- Verify: `cargo fmt --check && cargo test -p server db --offline --locked`

### [x] T2. External key provider, at-rest secret encryption, and rotation

- Waits on: T1, approval gate #2
- Files: `apps/server/src/keys.rs` (new), `apps/server/src/storage.rs`, `apps/server/src/security.rs` (only if shared key/zeroize helpers are needed)
- Interface:
  - `ExternalKeyProvider` trait (`active_key()`, `key_for_version(id)`) with `FileExternalKeyProvider::load(path)` (bounded read, `0600` & symlink rejection, non-secret `Debug`) and synthetic test provider.
  - Reuses `SecretEnvelope` (AES-256-GCM) with detectable ciphertext prefix/envelope framing for at-rest encryption of `apiKeys.key`, `providerConnections` secret columns/fields (`accessToken`, `refreshToken`, `apiKey`, `idToken`, and identified nested credential JSON fields), and `mitmSudoEncrypted` handling per T0.5/T0.6.
  - Mixed legacy-plaintext + encrypted read compatibility during migration and zero-plaintext-logging key rotation (`rotate_key` re-encrypts secret rows inside a single SQLite transaction).
- Test:
  - Round-trip encrypt/decrypt for `apiKeys` and `providerConnections` (including nested credential fields).
  - Migration of legacy plaintext DB and mixed plaintext/encrypted DB with external key.
  - Missing/wrong external key fails closed without exposing plaintext or corrupting rows.
  - Key rotation re-encrypts all secret rows atomically and keeps Debug/error/log output free of key/credential material.
- Verify: `cargo fmt --check && cargo test -p server storage --offline --locked && cargo test -p server keys --offline --locked`

### [x] T3. Sensitive DB export/import, settings routes, and fsync-consistent backup/restore

- Waits on: T1, T2, approval gate #3
- Files: `apps/server/src/api.rs`, `apps/server/src/storage.rs`, `apps/server/src/db.rs`
- Interface:
  - Wire real `GET /api/settings/database` (export) and `POST /api/settings/database` (import) and `GET`/`PATCH /api/settings` into `production_router`.
  - Sensitive DB export/import handlers require **both** valid authenticated session (+ CSRF on state-changing `POST`/`PATCH`) **and** `verify_reauth_credential` (`strict_reauth_credential` checking `Password` or `CliToken` via `AuthConfig`) before body parsing or DB access.
  - `GET /api/settings` and export responses project `mitm_sudo_configured: bool` only and omit `mitmSudoEncrypted` ciphertext (`T0.6`); `POST /api/settings/database` preserves existing target `mitmSudoEncrypted` state (`T0.6`).
  - Live backup/restore helper using SQLite online/consistent snapshot to `0600` `O_NOFOLLOW` temp file, fsync content, atomic rename, dir fsync (`DurabilityUncertain` on post-rename dir-fsync failure), and full validation/decryption before live DB replacement.
- Test:
  - Re-auth matrix on `/api/settings/database`: anonymous, missing/empty/forged/duplicate CLI token, mixed JWT+CLI-only without session, wrong password, and valid session + valid password/CLI-token controls.
  - Export redaction/envelope verification (zero plaintext API keys/tokens, zero `mitmSudoEncrypted`), atomic import failure rollback, and `mitm_sudo_configured` preservation.
  - Live backup/restore failpoints (pre-rename preserves live DB; post-rename dir-fsync failure surfaces `DurabilityUncertain`).
- Verify: `cargo fmt --check && cargo test -p server api --offline --locked && cargo test -p server storage --offline --locked`

### [x] T4. Server CLI wiring, alternate-umask permission verification, and E2E integration

- Waits on: T3
- Files: `apps/server/src/main.rs`, `apps/server/tests/` (integration tests including isolated child-process umask tests), `frontend/web/src/routes/dashboard/` & `frontend/web/tests/production-auth.spec.ts` (if settings/DB management UI is included)
- Interface:
  - Extend `main.rs` CLI flags with explicit `--data-dir <path>` and `--key-file <path>` alongside `--auth-config <path>`, failing closed if persistence/key configuration is absent or invalid when durable routes are requested.
  - Child-process permission harness testing DB/WAL/backup/export creation under both `umask 0002` and `umask 0077` in isolated child processes (avoiding process-global umask races in parallel Rust tests).
  - End-to-end verification that restart preserves persisted state without weakening P1 auth/session/CSRF/limiter boundaries.
- Test:
  - Isolated child-process `umask 0002` and `0077` runs prove `0700` dirs and `0600` DB/WAL/backup/export files.
  - Server restart with same `--data-dir` + `--key-file` preserves settings/connections/API keys while continuing to rotate/invalidate in-memory sessions cleanly (or documented durable session choice).
  - Workspace default & `e2e-fixture` builds, `npm run check && npm run build`, and `npm run test:e2e:production-auth` remain passing.
- Verify: `cargo fmt --check && cargo test --workspace --offline --locked && cargo test --workspace --features server/e2e-fixture --offline --locked && npm --prefix frontend/web run check && npm --prefix frontend/web run build`

## Review focus

- No plaintext credentials/API keys/external keys in SQLite rows, exports, backups, logs, Debug output, or repo files.
- `Cargo.lock` updates stay strictly scoped to approved `sqlx` SQLite dependencies and remain reproducible under `--offline --locked`.
- Re-auth (`Password` / `CliToken`) executes after session/CSRF and before body parsing on sensitive DB export/import routes.
- Atomic pre-replacement validation and `DurabilityUncertain` reporting on live backup/restore.
- Explicit `0700`/`0600` + symlink rejection across DB, WAL, backup, and export paths verified under alternate umasks.
