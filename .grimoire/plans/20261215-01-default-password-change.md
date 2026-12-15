<!-- plan
status: in-progress
phase: 1 of 1
-->
# Plan: Default password, forced change, and password reset

_Run or resume: read `references/plan-execute.md`._

**Goal:** New installs log in with `routrix-password`, must change it at first login, can change it in Settings, and can reset it from the terminal without data loss.
**Branch:** feat/default-password-change
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** option C, picked by the user - server enforces the change, not only the UI. Rejected: A (hint always shown), B (change is optional).
**Assumptions:**
- Only `routrix-password` counts as default. Existing installs on `routrix-local-dev-password` are not forced.
- New password: 8..4096 bytes, not the current one, not `routrix-password`, not `routrix-local-dev-password`.
- A change revokes all sessions and refresh families, then issues a new pair to the caller.
- "Reset password" means `make reset-password` in the terminal. No reset without login in the web UI.
**Out of scope:** `/v1` API key auth; the public constant `SYNTHETIC_CLI_TOKEN` (`provision_test_auth.rs:10`, separate fix); non-loopback/HTTPS exposure.
**Security:**
- Public default password: forced change enforced on server, covered by T3.
- Password guessing through the change route: shares the login rate limiter, covered by T3.
- Corrupt `auth.json` on crash (lockout): temp file 0600 + fsync + rename, covered by T2.
**Created:** 2026-12-15 07:44 (WIB)
**Updated:** 2026-12-15 07:44 (WIB)

## Tasks

### [x] T1. DESIGN.md from the current UI (CODER: agy)

- Waits on: none
- Files: DESIGN.md (new)
- Interface: `ui-design` build steps 1-3; describe existing styles only.
- Test: none, docs only
- Edge cases: none: docs only
- Verify: `ls DESIGN.md` -> file exists

### [x] T2. Auth core: rewrite password safely (CODER: agy)

- Waits on: none
- Files: apps/server/src/features/auth/{config.rs,config_codec.rs}, apps/server/src/shared/security/fs_private.rs (edit)
- Interface: new salt + PBKDF2 verifier only; keep session key, CLI token, origin, lifetime. `replace_private_file(path, bytes)` atomic. A public function sets the password of an existing `auth.json` and returns the new config.
- Test: old password fails, new one passes, other fields unchanged, file mode 0600.
- Edge cases: missing or unreadable file: error, nothing written. Invalid new password: error, file unchanged.
- Verify: `cargo test -p server --offline --locked` -> pass

### [x] T3. Change route and forced-change gate (CODER: native, was agy)

- Waits on: T2
- Files: apps/server/src/{api.rs,routes.rs,main.rs}, shared/http/{state.rs,guards.rs}, features/auth/{handlers.rs,password_body.rs}, features/settings/handlers.rs, audit/API_ROUTE_APPENDIX.md, apps/server/tests/compatibility_corpus.rs and compatibility_corpus/{manifest_auth_cli.rs,contracts_core.rs}, api_tests (edit)
- Interface:
  - `POST /api/auth/password` `{currentPassword,newPassword}`; session + origin + CSRF; 200 with new cookies.
  - `GET /api/settings/require-login` adds `defaultPassword: bool`.
  - While default: `authenticate_production` returns 403 `password_change_required`. Exempt: session, csrf, logout, refresh, password route.
  - State swaps config at runtime (std `RwLock`); changes are serialized. Default flag computed once at startup.
- Test: default blocks a data route and a mutation; change unblocks without restart; other session is revoked; old password cannot log in; corpus count 177; require-login body updated in `contracts_core.rs:38` and `api_tests/compatibility_crud_tests.rs:95`; `/api/auth/reset-password` stays absent.
- Edge cases: wrong current password: 401, counts to limiter. Locked IP: 429. Weak or default new password: 400. Unknown JSON key or body over 8 KiB: rejected. Write fails: error, old password still works.
- Verify: `make test-rust` -> pass (default and `e2e-fixture` builds)

### [x] T4. Terminal reset and provisioning (CODER: native, was agy)

- Waits on: T2
- Files: apps/server/src/bin/reset_password.rs (new), Makefile (edit)
- Interface: `make reset-password` sets `routrix-password` in `auth.json`, keeps data, prints "restart the server". `DEFAULT_DEV_PASSWORD ?= routrix-password`. `provision` creates `password.txt` only in the branch that provisions, then deletes it after use; echo texts updated.
- Test: reset on a temp config: default password verifies.
- Edge cases: no `auth.json`: message "run make provision", exit 1. A user's own `password.txt` is used and kept.
- Verify: run `make provision STATE_DIR=<same temp dir>` twice -> both succeed, no `password.txt` after either run

### [x] T5. UI: login hint, forced change, Settings card (CODER: native, was agy)

- Waits on: T1, T3
- Files: frontend/web/src/features/auth/{ui/LoginForm.svelte,ui/ChangePasswordForm.svelte (new),services/auth-api.ts}, features/dashboard/components/DashboardShell.svelte, features/settings/{ui/SettingsPage.svelte,services/settings-api.ts}, unit tests
- Interface:
  - Login shows `default: routrix-password` only if `defaultPassword` is true.
  - If true after login, DashboardShell shows only the change form (plus logout).
  - A 403 `password_change_required` is its own state in `auth-api.ts`: show the change form, never refresh or redirect to login.
  - Settings has a "Change password" card: current, new, confirm.
- Test: hint and form visibility by flag; confirm mismatch blocks submit; a data call returning 403 `password_change_required` shows the change form, with no refresh call and no navigation to login.
- Edge cases: require-login fails: no hint, server gate still applies. Double submit: button disabled. Server error: show message, keep form.
- Verify: `npm --prefix frontend/web run check && npm --prefix frontend/web run test:unit` -> pass

## Review focus

- A route that skips the gate: covered by T3
- Lockout from a bad write or a stale in-memory config: covered by T2, T3

Final check after T5: `npm --prefix frontend/web run test:e2e:production-auth` and `test:e2e:dashboard`.
