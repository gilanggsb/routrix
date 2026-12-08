<!-- plan
status: completed
phase: 4 of 4
-->
# Plan: Security policy and minimal compatibility foundation

_Run or resume: read the Grimoire plan execution guidance._

**Goal:** Implement a deterministic, local-only Rust/Axum security and compatibility vertical slice without claiming historical parity.
**Branch:** feat/initial-skeleton
**Approach:** Four serial, test-first tasks: security primitives, envelope/storage semantics, typed API/auth/alias boundary, then compiled Rust-served frontend E2E. Use only existing dependencies where possible and synthetic local fixtures. Rejected: historical route recreation (source is absent and audit is evidence only), real provider/network traffic, and production external-key/auth integrations (not safely inferable in this repo).
**Assumptions:** The approved policy documents authorize implementation within this bounded slice. Unresolved implementation details are resolved to reversible fail-closed local behavior and recorded as rulings. No secrets, environment reads, credentials, or external network are used.
**Out of scope:** historical API parity, real database/migrations, production auth/session, external key provider, provider integrations, real network SSRF probing, and committing implementation phases.
**Security:** CLI token value validation, redaction, secret envelope, SSRF save/use and redirects, and filesystem permissions are covered by T1-T2; route authentication and non-public dashboard chat by T3-T4.
**Previous phase:** .grimoire/plans/20261206-01-mvp0-contract-plan.md
**Created:** 2026-12-08 00:00 (WIB)
**Updated:** 2026-12-08 (WIB) — implementation and revised-scope closure complete; independent review APPROVED after three bounded evidence-script fix rounds

## Tasks

### [x] T1. Security primitives

- Waits on: none
- Files: apps/server/src/security.rs, apps/server/src/lib.rs (new), apps/server/Cargo.toml only if required; deterministic unit tests
- Interface: opaque CLI-token verifier configured by explicit test/application value; versioned AES-256-GCM secret envelope with injected synthetic key and random nonce; redactor; resolver-injected URL save/use validation and redirect-chain policy; 0700/0600 filesystem helpers
- Acceptance: forged/missing/empty/duplicate CLI token rejected; valid opaque token accepted without logging it; secret redaction never emits secret; tamper/forgery/wrong/missing key fail closed; loopback/private/link-local/metadata/IPv6/malformed and deterministic DNS-to-internal URLs rejected; unresolved hostnames fail closed; every redirect target is revalidated, including public-to-internal rejection; controlled public fixture accepted; directory/file modes enforced on every created level and symlink target/ancestor writes rejected where supported.
- Filesystem path ruling: reject `.` and `..` path components fail-closed rather than normalizing them; walk components from the filesystem root and reject every symlink encountered. This prevents `link/../target` traversal from bypassing the ancestor scan. Directory creation is level-by-level with explicit 0700 on each newly created level and re-enforcement of 0700 on an existing requested directory. The std-based check/create sequence is not claimed race-free (2026-12-08).
- Edge cases: duplicate auth header -> reject; empty token -> reject; key mismatch/missing or modified envelope -> error without plaintext; malformed URL/redirect -> reject; DNS fixture returning loopback/private/link-local/metadata/IPv4-mapped internal -> reject; redirect chain over cap -> reject; permission assertions skipped only on unsupported platform with explicit test result.
- Dependencies: `ring 0.17.14` is explicitly approved in T1 fix round 1 to replace insecure custom XOR/SHA-256 with vetted AES-256-GCM, including random nonces and authentication; `url 2.5.9` is required for standards-based URL/host parsing; direct `libc 0.2.191` (already transitive) supplies the platform-correct `O_NOFOLLOW` flag for symlink-safe writes. All are resolved through Cargo.lock normally; direct `sha2` was removed.
- Verify: cargo fmt --check; cargo test -p server security -> all pass; cargo check --workspace.

### [x] T2. Envelope and import/export semantics

- Waits on: T1
- Files: apps/server/src/storage.rs plus tests; minimal `lib.rs` module wiring and T1 `SecretEnvelope` byte accessors only
- Interface: encrypted-envelope round trip over synthetic external-key handle; generic credential export/import; mitmSudoConfigured boolean projection and omitted-field preservation for existing target / unconfigured fresh target; fsync-consistent backup helper using temp local files.
- Acceptance: envelope round-trips with injected synthetic key; wrong/missing key and corrupt/unsupported envelope fail closed without partial state; export contains no plaintext secret or MITM ciphertext; omitted mitmSudo field preserves existing state and leaves fresh state false; file/dir modes and backup sync/rename/temp-cleanup behavior are exercised without real secrets.
- Edge cases: empty/malformed envelope -> reject; missing export field -> preserve/false by target state; pre-rename backup failure leaves destination intact; post-rename parent-directory fsync failure reports `DurabilityUncertain` (replacement committed, durability unconfirmed) and never claims unchanged; no secret-bearing fixture values.
- Ruling: T2 uses an in-memory synthetic state store and the approved T1 `SecretEnvelope`; it does not implement or claim deployed DB/migration compatibility, production key-provider integration, or backup of live state. MITM state is absent from the authenticated export format and the sole public import behavior always preserves target state. Atomic byte import validates/decrypts before replacement. Generic fields use authenticated fixed-header length-prefixed encoding; invalid empty input is rejected before export. Backup creates operation-owned `create_new`/`O_NOFOLLOW` temps, forces 0600 on the opened temp independent of umask, fsyncs content, atomically renames, then fsyncs the containing directory where supported. Pre-rename failures preserve the destination; post-rename sync failure yields `DurabilityUncertain` with the replacement committed and no rollback claim. Test-only failpoints verify post-create cleanup and parent-sync semantics without production bypass. Alternate-umask testing is not performed because process-global umask mutation is race-prone in parallel unit tests; T1's deterministic per-level chmod behavior is reused without weakening it.
- Dependencies: no T2 dependencies added; the compact synthetic format avoids serialization dependencies.
- Verify: cargo fmt --check; cargo test -p server storage --offline --locked; cargo check --workspace --offline --locked.

### [x] T3. Typed API boundary, auth-protected basic-chat, and alias service

- Waits on: T1, T2
- Files: apps/server/src/api.rs (new) plus minimal `lib.rs` wiring; no changes to `security.rs`/`storage.rs`
- Interface: synthetic `DashboardAuthVerifier` (explicit configured value injected, distinct from `security::CliTokenVerifier`; unconfigured construction fails closed as 503); handler-level chat completions with JSON-only synthetic marker (`synthetic: true`, `provider: null`); alias service with `setModelAlias(alias, model)` argument order; `AliasService` is synthetic in-memory.
- Acceptance: missing/empty/duplicate/invalid auth denied 401; anonymous and `requireLogin=false` denied; valid synthetic dashboard auth succeeds with synthetic marker; valid CLI token does not grant dashboard chat; unconfigured verifier returns 503 and empty configured value is rejected; alias create/idempotent same-value/overwrite succeed, empty alias/model and unknown alias are explicit 4xx; production router construction cannot enable the fixture responder.
- Edge cases: invalid auth header encoding and mixed valid/invalid duplicates (both orders) -> 401 with cardinality preserved; auth executes before content-type/body extraction so malformed unauthenticated bodies remain 401 (or 503 unconfigured/production fixture unavailable); chat body must be an object with present boolean `requireLogin`, optional non-empty string `modelAlias`, and no unknown fields; null/array/non-boolean/empty/unknown -> 400; no SSE; no secrets or tokens echoed in errors/logs.
- Dependencies: direct `serde_json 1.0.157` added (already transitive via axum/sqlx) for typed JSON request/response handling; direct `tower 0.5.3` with `util` promoted from Axum's locked transitive dependency, required only for real router `ServiceExt::oneshot` request/response tests. Both resolved through Cargo.lock normally.
- Ruling: the dashboard auth boundary is an explicit, isolated synthetic verifier distinct from the CLI-token domain; CLI-token verification alone is never treated as a complete dashboard session or password re-auth. Unconfigured dashboard auth/key/provider in production wiring fails closed (unavailable), never falling back to a public route or test fixture. The fixture chat responder is clearly isolated (test-only construction; production cannot enable it without an explicitly configured test key), and responses are marked synthetic/non-provider. If a historical compatibility contract is needed beyond this documented target, exact gaps are recorded instead of invented parity.
- Verify: cargo fmt --check; cargo test -p server api --offline --locked; cargo test -p server security --offline --locked; cargo test -p server storage --offline --locked; cargo check --workspace --offline --locked.

### [x] T4. Rust-served frontend dashboard route and production E2E

- Waits on: T3
- Files: frontend/web/src/routes/dashboard/chat/+page.svelte (or minimal route contract), frontend/web/tests/security-compat.spec.ts, server static fallback/auth integration as needed
- Interface: dashboard `/dashboard/chat` route is non-public and displays synthetic chat contract only after auth; browser tests run against compiled Rust-served frontend.
- Acceptance: production build and Rust server serve dashboard route; browser verifies anonymous denial, explicit valid synthetic auth path, and no provider/network dependency; existing foundation E2E remains passing.
- Edge cases: direct route load, missing auth, refresh, JSON-only response; no third-party network.
- Ruling: static local-only frontend production output is served by the loopback Rust binary. Default server wiring uses an unconfigured dashboard verifier and no fixture responder. Valid synthetic E2E success exists only behind compile-time Cargo feature `e2e-fixture` (disabled by default), with fixture construction cfg-gated and a fixed non-secret credential used only by local E2E. The UI stores credentials only in component memory; refresh clears them. API routes match before static fallback, while `/dashboard/chat` refresh serves prerendered production output. Historical parity remains explicitly unclaimed.
- Verify: git diff --check; cargo fmt --check; cargo test/check/build workspace offline locked; default and `e2e-fixture` build/check; npm run check; npm run build; npm run test:e2e against compiled feature-gated Rust server.

## Explicit implementation rulings/blockers

- External-key provider: use an injected synthetic key interface only; production provider selection is a blocker/out of scope because no approved provider or credential exists.
- Envelope format: local versioned AES-256-GCM envelope using explicitly approved `ring 0.17.14`; random nonce stored in each envelope and version authenticated as AAD; no new public schema or migration is introduced.
- Auth/session: use a deliberately explicit synthetic dashboard auth boundary for tests, not a production session implementation; production auth is a blocker/out of scope.
- SSRF: enforce resolver-injected deterministic URL policy at save and use boundaries; fail closed for unresolved or empty DNS fixture results; revalidate each redirect target; do not resolve/probe third-party networks. IPv6 policy ruling: default-deny everything except documented globally-routable unicast 2000::/3, minus IETF-protocol/reserved 2001::/23 (covers benchmarking 2001:2::/48, ORCHID 2001:10::/28 and 2001:20::/28) and documentation 2001:db8::/32; all other classes (loopback, unspecified, ULA fc00::/7, link-local fe80::/10, deprecated site-local fec0::/10, multicast ff00::/8, IPv4-mapped/compatible) fail closed (2026-12-08).
- Compatibility: this is a new-repo synthetic contract, not historical parity; audit route counts remain unimplemented evidence.

## Review focus

- Fail-closed behavior for trust boundaries and no secret disclosure.
- SSRF coverage includes all required address classes and redirects without external networking.
- Omitted mitmSudo import semantics and alias argument order are exact.
- Production E2E uses compiled Rust-served assets and cannot silently use the dev server.

## Revised-scope closure amendment (2026-12-08)

The user retrospectively accepted evaluation of MVP-0 against this new Rust/SvelteKit baseline and synthetic fixture evidence. This does not backdate G4: approval-before-implementation was not met, so the original production/historical gate remains unmet/superseded. The complete dated deviation register, target dirty snapshot identity, exact T0.1–T0.10 and revised G1–G8 matrix, command logs, limitations, and follow-up acceptance criteria are in [`../evidence/20261208-mvp0-revised-scope/closure-report.md`](../evidence/20261208-mvp0-revised-scope/closure-report.md). Independent review **APPROVED on 2026-12-08** after three bounded evidence-script fix rounds (exact capture, unique-owned cleanup, and supervisor-owned lifecycle with terminating signal traps). Approval is only for the revised-scope closure snapshot; original production/historical parity remains unmet/superseded and all listed production risks remain OPEN.

Known boundaries that must survive closure: actual alias route `/api/models/alias` differs from historical `PUT /api/models`; alias route tests do not explicitly cover `alias == model`; `CliTokenVerifier` is not wired to a sensitive DB route; filesystem checks have documented check/open TOCTOU and no alternate-process-umask/non-Unix runtime coverage; no production cookie/header-trust/limiter; synthetic resolver is not provider transport and does not solve DNS rebinding; no real DB/key provider/migration/provider/SSE/parity.

## Later phases

Named follow-up phases and acceptance criteria are defined in the closure report:

- **P1 Production Trust Boundary:** auth/session/re-auth/cookies/limiter/header trust and actual sensitive DB-route CLI verifier wiring.
- **P2 Durable Persistence, Keys, Migrations, and Backup:** real DB/external-key provider/schema migration/permissions/live backup.
- **P3 Provider Outbound Transport and SSRF Enforcement:** redirect handling, resolver-to-connect pinning/peer verification, and DNS-rebinding fixtures.
- **P4 Production Chat, SSE, Cancellation, Alias Persistence, and Route Migration:** real providers, SSE/cancellation, persistence, and historical route handling.
- **P5 Historical Compatibility and Cutover:** old route behavior and mandatory historical parity fixtures.

All production risks remain OPEN. Synthetic approval is not a deployment, exposure, migration, provider, or cutover waiver.
