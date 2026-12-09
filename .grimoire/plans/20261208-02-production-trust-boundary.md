<!-- plan
status: completed
phase: 1 of 1
-->
# Plan: P1 Production Trust Boundary

_Run or resume: read the Grimoire plan execution guidance._

**Goal:** Add a real local production authentication/session trust boundary to the default Rust build without treating the synthetic `e2e-fixture` verifier as production auth.
**Branch:** feat/initial-skeleton
**Approach:** Explicit file-backed configuration injected through `--auth-config`, with an absent/invalid config failing closed; reuse `ring` AEAD/PBKDF2/HMAC and hand-rolled HTTP cookies to avoid a new dependency. Rejected: environment-based secrets (would read unapproved host state), fixture credential in default wiring (not production auth), and broad DB/provider work (separate phases).
**Assumptions:** Implementation ruling (reversible, within the user-approved production-auth scope, 2026-12-08): configuration lives in an explicit operator-created local file supplied via `--auth-config`; the exact file format/binary layout is chosen by this task, not pre-approved by the user. Absent/invalid config fails closed. Provisioning reads synthetic/operator input from stdin without echo and writes only verifier/key material; this task will not inspect an existing host config or secret. Loopback binding remains mandatory. In-memory sessions/limiter are intentionally single-process and non-durable until P2. Lifecycle clarification chronology (2026-12-09): a premature recovery record claimed blanket acceptance of macOS SIGKILL/crash orphan residuals for both server and Playwright trees; that wording was not authorized, the workflow was paused, and it is corrected here. Actual narrow user decision (2026-12-09): the user accepts the documented residual ONLY for the owned server orphan after launcher SIGKILL/crash on macOS, where the next run's canonical port 20127 preflight fails closed and cleanup is manual only with no unknown-process action. The user explicitly rejects treating Playwright CLI/worker/browser cleanup as best-effort during ordinary SIGTERM/SIGINT/deadline; T3 must prove ordinary worker/browser cleanup, including failed CLI graceful shutdown, or remain BLOCKED, with no blanket acceptance of Playwright crash/orphan risk. This is not retroactive authorization for the prior incident, whose process identity and impact remain UNKNOWN. Launchd feasibility record (2026-12-09): the user expanded T3 feasibility scope to user-scoped per-run launchd containment while retaining strict ordinary Playwright cleanup and no stale numeric PID/PGID signaling. Official `launchd.plist(5)` semantics are that `AbandonProcessGroup=false` kills remaining processes only with the same PGID, and `ExitTimeOut` bounds TERM→KILL for the job. Installed Playwright browsers use `detached:true`/a new PGID, and failed browser/worker shutdown uses numeric PID/negative-PGID fallback, so launchd would not contain the detached browser group or remove the stale numeric-signaling risk. The same independent reviewer returned BLOCKED; no launchd job, plist, listener, or test was implemented or run, and T3 remains unapproved. Final user decision (2026-12-09): keep T3 blocked and stop; the strict Playwright ordinary-cleanup requirement is retained, launchd containment remains BLOCKED, and no further feasibility work, supervisor design (including Chromium-only connectOverCDP), or auth-bearing E2E is authorized. The narrow owned-server orphan residual decision is unchanged. T3 reopened by explicit user approval (2026-12-09): implemented direct-handle single-flight teardown (`detached: false`, no numeric `-pgid` signaling) and direct-handle Chromium supervisor via `connectOverCDP` + nonce-authenticated loopback `worker.endpoint` monitor; after addressing independent review `NEEDS_CHANGES` findings (safety-probe containment, listener/buffer cleanup, `listenServer`/`closeServer`, `allWorkerSockets`, repeated-signal handling, and `/dashboard/chat` state handling), independent re-review returned **APPROVED** (2026-12-09).
**Out of scope:** DB/key-provider/migration/backup integration, provider transport/SSRF connect pinning, real provider chat/SSE, durable aliases, historical parity, deployment proxy configuration, and committing auth implementation.
**Security:** session forgery/secret disclosure -> T1/T2; CSRF and auth-order bypass -> T2/T3; spoofed client identity and limiter bypass -> T2; fixture/default-build confusion -> T3.
**Previous phase:** `.grimoire/plans/20261208-01-security-compatibility-foundation.md`
**Created:** 2026-12-08  (WIB)
**Updated:** 2026-12-09  (WIB)

## Tasks

### [x] T1. Auth configuration, constant-time verifier, and session primitives

- Waits on: none
- Files: `apps/server/src/auth.rs` (new), `apps/server/src/security.rs` (edit only for shared constant-time/key helpers), `apps/server/src/lib.rs`, `apps/server/Cargo.toml` only if a dependency is proven necessary; focused unit tests
- Interface: versioned config file parser with explicit `AuthConfig::load(path)`; `AuthConfig` holds PBKDF2 password verifier, CLI re-auth verifier, session AEAD key, canonical origin, cookie mode, and bounded session lifetime; `SessionCodec::issue/verify`; constant-time verifier; no secret-bearing `Debug`/Display. Canonical origin is exact and validated at load time; request `Host`, `Forwarded`, and `X-Forwarded-*` never relax origin or Secure-cookie policy. Loader reads only the explicit path, uses a bounded read, and rejects symlinks and insecure production file permissions where supported; tests generate an owned synthetic file consumed directly by server/tests without shell `cat`/read/output of its bytes.
- Test: malformed/missing/unsupported/oversized/symlink/insecure-permission config fails closed; PBKDF2 valid/invalid password and CLI values; session round trip, expiry, tamper, wrong key, malformed payload, rotation/revocation identifier; cookie serializer/parser flags; no secret in debug/error output
- Edge cases:
  - empty/truncated/trailing/oversized/unknown-version config -> error and no auth availability
  - config symlink or group/world-readable mode on Unix -> reject; unsupported permission semantics are documented and tested on supported platforms
  - expired/zero/far-future/overflow timestamps -> reject
  - duplicate/malformed cookie/header -> reject without fallback
  - wrong-length key/salt/verifier -> reject
  - invalid UTF-8/control characters in cookie fields -> reject
  - cookie `Secure` -> only HTTPS mode; loopback HTTP mode omits Secure and documents why
- Verify: `cargo fmt --check && cargo test -p server auth --offline --locked && cargo check --workspace --offline --locked` -> all pass

### [x] T2. Default production routes, CSRF, trusted socket identity, and limiter

- Waits on: T1
- Files: `apps/server/src/api.rs`, `apps/server/src/main.rs`, `apps/server/src/auth.rs`; route/unit tests
- Interface: `app_with_config`; default `main` accepts explicit `--auth-config <path>` only and fails closed without it; `into_make_service_with_connect_info::<SocketAddr>`; `POST /api/auth/login`, `GET /api/auth/session`, `POST /api/auth/logout`, `GET /api/auth/csrf`; auth and bounded unauthenticated body extraction precede parsing; login itself requires exact canonical-origin / Fetch-Metadata validation (login CSRF defense); every authenticated state-changing route requires constant-time CSRF token; login limiter uses deterministic injected clock with bounded concurrency and threshold/lockout/reset; PBKDF2 runs off the async worker through bounded blocking work; socket peer is authoritative and forwarding/Host headers never alter identity/origin/Secure policy. If production config is supplied, it always selects production auth even in an `e2e-fixture` build—fixture auth fallback is impossible.
- Test: anonymous denial; cross-origin/missing-invalid-origin login denial and same-origin control; invalid/valid login; duplicate auth/cookie inputs; session expiry/invalidity/logout; rejected replay after logout/expiry/startup-key rotation; CSRF missing/wrong/duplicate and valid control; consistent cookie removal path/attributes; malformed/oversized unauthenticated body rejected before expensive work; forwarded/Host spoof does not change identity/origin/limiter/Secure policy; limiter threshold, lockout, reset, concurrent attempts and bounded PBKDF2 concurrency; absent config returns 503; production config wins over fixture build
- Edge cases:
  - absent/unreadable config -> 503, no public fallback
  - cross-origin login or missing/invalid browser origin metadata -> deny before password verification; configured same-origin login proceeds
  - repeated failed login at threshold -> lockout; after injected reset time valid login succeeds
  - concurrent failures -> no threshold or PBKDF2 concurrency bypass; async request workers are not blocked by password hashing
  - oversized unauthenticated login body -> reject before parse/hash
  - `Host`, `Forwarded`, `X-Forwarded-For`, `X-Real-IP`, and `X-Forwarded-Proto` supplied by direct peer -> ignored for canonical origin, cookie Secure policy, and client identity; raw values are never logged
  - missing/duplicate/malformed session or CSRF cookie -> fail closed
  - logout revokes current session only and clears using the same name/path/mode attributes; replay of revoked cookie denied
  - server restart or session-key rotation -> prior session fails predictably with no fallback
  - production config plus `e2e-fixture` feature -> production auth selected, fixture header cannot authenticate
- Verify: `cargo fmt --check && cargo test -p server api --offline --locked && cargo test -p server auth --offline --locked && cargo test --workspace --offline --locked` -> all pass

### [x] T3. Static frontend production auth flow and default-build E2E

- Waits on: T2
- Files: `frontend/web/src/routes/dashboard/login/+page.svelte` (new) or dashboard route as needed, `frontend/web/src/routes/dashboard/chat/+page.svelte`, `frontend/web/tests/production-auth.spec.ts` (new), `frontend/web/playwright.config.ts`, minimal server launcher/config fixture wiring; no `e2e-fixture` auth bypass
- Interface: production-shaped E2E launcher creates a temporary synthetic config file and starts the default binary with `--auth-config`; browser uses same-origin credentials and CSRF; no synthetic dashboard header; default binary remains fail-closed when launcher config is absent
- Test: compiled default-feature Rust server E2E covers anonymous denial, cross-origin login denial, invalid login, valid login, tampered/expired session denial, CSRF/origin denial, cookie attributes, logout/revocation and rejected replay, startup/session-key rotation invalidation, spoofed Host/forwarding headers, limiter lockout/reset, and oversized unauthenticated body; existing static smoke remains passing; no third-party requests and no raw credential/session/CSRF values in UI/console/URLs/logs/traces/HAR/screenshots/evidence
- Edge cases:
  - refresh preserves only valid cookie-backed session; logout/revocation denies replay
  - cookie flags differ exactly by loopback HTTP vs documented HTTPS mode
  - invalid/expired config launcher fails closed and cleans temporary config/process
  - credentials/session/CSRF values appear only in necessary protected request/cookie transport; none appear in browser UI, console, URLs, server logs, test logs, traces, screenshots, HAR, or committed evidence artifacts; raw headers/bodies are never logged
  - test-only generated config is passed to the owned server without shell `cat`/read/output and is removed during owned cleanup
  - fixture feature remains separately labeled and cannot satisfy production-auth E2E
- Verify: `npm run check && npm run build && npm run test:e2e:production-auth` -> 0 errors, production build pass, all scoped browser tests pass against default-feature release with owned cleanup

## Review focus

- Session/auth material never appears in logs, debug, errors, browser text, or evidence artifacts.
- Default build cannot authenticate without explicit valid config; `e2e-fixture` cannot bypass production auth.
- Auth and CSRF execute before body parsing; duplicate/malformed trust inputs fail closed.
- Socket identity is authoritative; forwarding headers cannot bypass limiter/trust.
- Cookie mode, expiry, rotation, revocation, and limiter semantics are deterministic and tested.
- No real provider/network/DB/key-provider traffic is introduced.

## Later phases

- P2: durable DB, external key provider, schema/migration, backup/permission integration.
- P3: provider outbound transport and resolver-to-connect SSRF/DNS-rebinding enforcement.
- P4: real chat/SSE/cancellation, durable aliases, historical route migration.
- P5: historical compatibility corpus and cutover review.
