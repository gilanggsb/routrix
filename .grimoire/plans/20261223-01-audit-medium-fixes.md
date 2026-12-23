<!-- plan
status: in-progress
phase: 1 of 1
-->
# Plan: Fix the three Medium findings of the security audit

_Run or resume: read `references/plan-execute.md`._

**Goal:** The privacy firewall never turns itself off, proxy passwords are sealed like other secrets, and a hijacked session cannot send stored provider keys to a new host.
**Branch:** fix/audit-medium
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Ask for the dashboard password when a stored key would go to a new origin - one rule covers connections and provider nodes, and it reuses the existing reauth check. Rejected: always ask for the API key again (a node edit has no key field, and one node can serve many connections); drop the stored key silently (breaks routing without a clear reason).
**Assumptions:** a missing `privacyFirewall` setting still means the default `log_only`, only an unreadable or invalid one rejects requests; origin = scheme + host + port, so a path change needs no password; typing a new API key in the same save needs no password; an old sealed (v1) export that holds a plaintext proxyPassword is rejected on import, encrypted v2 backups still import
**Out of scope:** the 10 Low findings, including the missing lockout on wrong reauth passwords; the proxy password following a changed proxyUrl; any change to the audit report
**Security:** key sent to a new host through a node, not a connection: T3; two parallel requests passing the check separately: T3; migration leaves or loses a secret: T2
**Created:** 2026-12-23 08:15 (WIB)
**Updated:** 2026-12-23 09:26 (WIB)

Paths are relative to `apps/server/src/` unless they start with `frontend/` or `docs/`. CODER is native for all tasks. T1 is done directly; T2, T3, and T4 go through task-runner with review.

## Tasks

### [x] T1. The gateway rejects requests when the privacy policy cannot be loaded

- Waits on: none
- Files: `shared/http/state/privacy.rs`, `features/gateway/executor/privacy_gate.rs`, `features/privacy/handlers.rs`, `api_tests/privacy_policy_tests.rs`, `docs/privacy-firewall.md` (edit)
- Interface: `privacy_active(&self) -> Result<Arc<ActivePrivacy>, DbError>`. Callers map the error as they already do for `known_credentials()`. A failed load is logged and never cached.
- Test: `unreadable_policy_rejects_and_recovers`: settings read fails -> gateway answers 5xx and the upstream mock gets no request; read works again -> next request succeeds with the stored mode, no restart
- Edge cases: setting missing: default `log_only`; whole setting invalid: requests rejected, and a valid settings PATCH fixes it; one invalid custom rule: skipped as today. The current test that expects the default for a corrupt setting changes to expect an error
- Verify: `cargo test -p server privacy` -> all pass; the new test fails before the fix

### [x] T2. Proxy passwords are sealed, redacted, and migrated

- Waits on: none
- Files: `shared/storage/json_secrets.rs`, `shared/db_core/mod.rs` (SCHEMA_VERSION), `shared/db_core/migrations.rs`, `api_tests/put_secrets_preserve_tests.rs`, `db_tests/` migration tests (edit)
- Interface: `proxypassword` and `proxy_password` join `SENSITIVE_FIELD_NAMES`. **Approval-gated migration:** schema goes up one version; in the migration transaction, plaintext values of these two fields in `providerConnections`, `providerNodes`, and `proxyPools` are sealed with the active key.
- Test: `proxy_password_is_sealed_and_redacted`: after POST, the raw row has no plaintext and GET returns `[REDACTED]`; `migration_seals_plaintext_proxy_password`: an old-version row opens to the same value and the pool still resolves
- Edge cases: value already sealed: unchanged; empty value: unchanged; nested in `providerSpecificData`: sealed; failure before commit: rows and version unchanged; second start: no change
- Note: the existing automatic pre-migration backup still holds the old plaintext (file mode 0600), and an older binary cannot open the migrated database
- Verify: `cargo test -p server -- proxy_password migration` -> all pass

### [x] T3. Moving a stored key to a new origin needs the dashboard password

- Waits on: T2 (same storage helpers)
- Files: `features/models/candidate_repo.rs`, `features/providers/{handlers,node_handlers,validate_handlers}.rs`, `features/providers/credential_destination.rs` (new), `shared/http/mod.rs`, `shared/http/state.rs`, `api_tests/credential_destination_tests.rs` (new), `docs/auth-flow.md`
- Interface: `ApiError::ReauthRequired` -> 403 `{"error":"reauth_required"}`. The client repeats the request with the existing `x-routrix-reauth-password` or CLI token header. The check compares each stored-key connection's origin before and after the write, for connection PUT and node POST/PUT, inactive connections included. One lock in `ProductionState` covers check and write. Connection validate resolves its URL with the same function as the gateway.
- Test: one per path, each asserting the row is unchanged after 403: connection `baseUrl`; connection `provider` or `nodeId`; node `baseUrl`; new node whose ID matches a connection's provider. Plus: correct password -> saved; wrong password -> 401 and not saved
- Edge cases: same origin, new path: saved; new key and no old secret kept: saved; connection without a key: saved; no origin before, one after: 403; `baseUrl` empty with `url` set: validate and gateway use the same host; parallel node and connection updates: no key moves without a password
- Verify: `cargo test -p server credential_destination` and `cargo test -p server provider` -> all pass

### [x] T4. The provider forms ask for the password when the server needs it

- Waits on: T3
- Files: `frontend/web/src/features/providers/{services/providers-api.ts,logic/providers.ts,state/providers-state.svelte.ts}`, `ui/{ProviderConnectionForm,ProviderNodeForm}.svelte`, one shared password field component (new), `frontend/web/tests/feature-logic.test.ts`, `frontend/web/tests/dashboard-management.spec.ts`
- Interface: on `reauth_required` the form stays open, keeps its input, shows a password field with a short reason, and sends the same save with the header. Follow DESIGN.md and the existing field in `DatabaseRecoveryCard.svelte`.
- Test: unit: `reauth_required` leads to the password step, and the retry carries the header; e2e: change a base URL, enter the password, see it saved
- Edge cases: node delete that needs a password: same password step; wrong password: error shown, user stays signed in; cancel: nothing saved; password and API key cleared after success, cancel, or close; URL edited after the prompt: the server checks again
- Verify: `npm run check`, `npm run test:unit`, and the dashboard e2e spec in `frontend/web` -> all pass

Final check after T4: `cargo fmt --check`, `cargo test --workspace --locked`, `cargo test --workspace --features server/e2e-fixture --locked`, `npm run check`, `npm run test:unit`, `make test-e2e`.

## Review focus

- A path that changes a key's destination without the check: covered by T3
- Gateway stays down after one failed settings read: covered by T1
- Existing installs with a plaintext proxyPassword fail after the update: covered by T2
