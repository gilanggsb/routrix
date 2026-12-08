# MVP-0 revised-scope closure report

**Date:** 2026-12-08 (WIB)
**Target:** branch `feat/initial-skeleton`, base HEAD `29d707df362b173181091747898316844b2d8dc1`, plus the dirty implementation snapshot identified by [`snapshot-manifest.md`](snapshot-manifest.md)
**Historical audited baseline (different tree):** branch `audit/reverse-engineering-2026-12-06`, commit `1f3117cd4102fa576654301a7d7f7b207361492b`
**Disposition:** automated/local validation PASSED; independent reviewer **APPROVED 2026-12-08** after three bounded evidence-script fix rounds; complete task snapshot declared safe to stage/commit

## 1. Scope decision and evidence boundary

The user explicitly accepted the following on 2026-12-08:

> Setujui MVP-0 dinilai terhadap baseline repo Rust + SvelteKit baru. Historical Node routes/source yang tidak ada ditandai deferred/non-applicable, bukan dianggap gagal atau diam-diam direimplementasi. Synthetic security/compatibility fixtures menjadi evidence MVP-0, sementara production auth, DB, provider, SSE, dan parity dipindahkan ke fase berikutnya. Setujui pencatatan deviasi G4 dan penutupan gate G1–G8 berdasarkan evidence tersebut.

This is a **retrospective revised-scope/deviation acceptance dated 2026-12-08**. It authorizes evaluation and closure of the bounded Rust/SvelteKit synthetic MVP-0 implementation and its local tests. It does **not** backdate approval. In particular:

- G4's original rule required explicit approval **before implementation**. That temporal requirement was not met.
- The original production/historical parity gate is **unmet and superseded**, not magically passed.
- The revised-scope G4 and G1–G8 may close from the explicit 2026-12-08 acceptance, provided the evidence suite passes and limitations remain explicit.
- Future deviations still require documented prior approval before implementation, cutover, or a parity claim.
- The approval is not a deployment, network exposure, production credential, migration, provider, external DNS, or cutover waiver.

Historical sections in the T0 documents remain historical as of their recorded dates. Their old statements such as “0 tests”, “not authorized”, or “no lockfile” describe those earlier documentation tasks and are not silently rewritten as if they were false at the time.

### Three identities that must not be conflated

1. **Historical audit identity:** `audit/reverse-engineering-2026-12-06` at `1f3117cd4102fa576654301a7d7f7b207361492b`. It describes the audited Node application and historical contracts. `audit/**` is immutable in this closure.
2. **Target base identity:** `feat/initial-skeleton` at committed HEAD `29d707df362b173181091747898316844b2d8dc1`. This identifies only the committed Rust/SvelteKit foundation, not the uncommitted implementation.
3. **Implementation snapshot identity:** target base plus the complete dirty inventory and per-file/aggregate SHA-256 in `snapshot-manifest.md`. The snapshot hash, not HEAD alone, identifies the implementation evaluated here.

## 2. Revised acceptance and deviation register

Each row supplies the T0.1-required fields: baseline affected, rationale, impact/replacement, evidence, limitations, and decision.

| Policy | Baseline affected | Rationale | Impact / replacement | Evidence | Limitations | Decision on 2026-12-08 |
|---|---|---|---|---|---|---|
| T0.1 baseline/parity contract | Historical Node routing/retry/sticky/capability/quota, SQLite schema/migrations, and 176-route/148-registry inventory | The target repository is a new Rust/Axum + SvelteKit skeleton; absent historical source cannot honestly be edited or inferred | Historical source-path edits are N/A; applicable behavior is **DEFERRED**, not N/A. Synthetic MVP-0 proves only the bounded contracts listed below | Historical static documents remain under immutable `audit/**`; target source/tests and executed logs are separate evidence | No historical route, provider, database, routing, migration, quota, or behavioral parity; inventory counts are migration-surface references only | Revised MVP-0 baseline accepted. Original historical/production gate remains unmet/superseded |
| T0.2 canonical port | Historical 20127/20128 inconsistency | A single local loopback address is needed for deterministic compiled serving | Rust default and Playwright use `127.0.0.1:20127`; no public bind | `apps/server/src/main.rs`; `frontend/web/playwright.config.ts`; Rust address test; Playwright and production smoke logs | No deployment/container/legacy script migration evidence | Accepted for revised local MVP-0 only |
| T0.3 lockfiles/reproducibility | Historical Node tree had no committed package lock; target Rust/SvelteKit base differs | Reproducible offline/locked validation is required | Both `Cargo.lock` and `frontend/web/package-lock.json` are committed at HEAD. `Cargo.lock` additionally has authorized dirty dependency-resolution changes; package lock is tracked-clean | `git ls-files`; snapshot hashes; `cargo ... --offline --locked`; frontend existing-dependency checks/build | No dependency advisory scan, Dependabot, release artifact provenance, or clean install; HEAD alone omits dirty Cargo resolution | Accepted for revised local validation; release supply-chain work remains open |
| T0.4 CLI re-auth | Historical sensitive DB export/import handler trusted header presence | Establish a fail-closed value-verification primitive without inventing absent DB routes | `CliTokenVerifier` rejects missing, empty, forged, and duplicate values and accepts one configured opaque value | `apps/server/src/security.rs` unit tests | **Not wired to an actual sensitive DB export/import route**; no production session/re-auth/cookie/limiter/header-trust system | Synthetic primitive accepted; production risk OPEN |
| T0.5 credential encryption/export | Historical plaintext/schema/export concerns | Exercise authenticated encryption and atomic import semantics without claiming DB compatibility | AES-256-GCM versioned envelope with injected synthetic key; ciphertext-only export; wrong/missing key and corrupt payload fail closed | `security.rs`, `storage.rs` unit tests | No real DB, schema migration, production external-key provider, rotation, live backup, or permission integration | Synthetic storage contract accepted; production persistence work OPEN |
| T0.6 `mitmSudoEncrypted` disclosure | Historical settings response/export exposed ciphertext | Validate boolean-only projection and omission from synthetic export | Projection exposes `mitm_sudo_configured`; authenticated export omits MITM state; import preserves target state | `storage.rs` unit tests | Not wired to historical GET/PATCH settings or real export/import | Synthetic redaction semantics accepted; production route work OPEN |
| T0.7 SSRF save/use/redirect policy | Historical configurable provider URL save/use paths | Exercise deterministic policy without external or internal probes | URL parser + injected resolver reject internal/special-use targets at save/use and revalidate redirect fixtures | `security.rs` unit tests | Synthetic resolver is not provider transport; no redirect-following client integration, resolver-to-connect pinning, or DNS-rebinding solution; no network probe | Policy primitive accepted; production outbound transport risk OPEN |
| T0.8 file permissions/backup | Historical DB/backup/export permission and durability concerns | Exercise restrictive local helper semantics with synthetic files | Per-level 0700 directories, 0600 files, symlink rejection, owned temp + fsync + atomic rename, explicit durability-uncertain result | `security.rs`, `storage.rs` unit tests on this Unix host | Documented check/open TOCTOU remains; no alternate-process-umask test; no non-Unix runtime test; no live DB/WAL/backup integration or legacy remediation | Synthetic helper accepted; production integration risk OPEN |
| T0.9 basic chat | Historical missing `/api/dashboard/chat/completions` behavior | Provide a compiled, local-only, visibly synthetic compatibility fixture without provider traffic | Feature-gated synthetic JSON route and prerendered dashboard page; default production build fails closed | `api.rs`, Svelte route, Playwright 2-test suite, production-default smoke | No real chat/provider, SSE, streaming, cancellation, historical auth/session, or route parity | Fixture accepted; historical/production behavior DEFERRED |
| T0.10 alias argument contract | Historical contract was `PUT /api/models` calling `setModelAlias(alias, model)` | Preserve argument order in a typed local service and regression route | Actual target route is **`PUT /api/models/alias`**, with in-memory create/idempotent-same/overwrite/get behavior | `api.rs` route/service tests | Route differs from historical contract; test covers same mapping and overwrite but **does not explicitly test `alias == model`**; no persistence | Synthetic argument-order evidence accepted; historical route and persistence DEFERRED |

### Sequencing amendment for G4

The register above is the complete retrospective G4 record for this bounded implementation. Authorization was granted on 2026-12-08 after implementation existed. Therefore:

- **Original G4:** unmet because approval-before-implementation did not occur.
- **Revised G4:** may close on the dated explicit retrospective acceptance and this complete register.
- **Forward rule:** unchanged; every future deviation requires prior explicit approval and must record the same fields before implementation/cutover/parity claims.

## 3. Exact policy-to-source/test/evidence matrix

### T0.1–T0.10

| Policy | Applicable target source | Exact test/evidence | Revised result boundary |
|---|---|---|---|
| T0.1 | `Cargo.toml`; `apps/server/**`; `frontend/web/{package.json,package-lock.json,*.config.*,tsconfig.json,src/**,tests/**}` | Snapshot manifest; complete logs listed in §5 | Identifies and validates only the new Rust/SvelteKit dirty snapshot; historical behavior deferred |
| T0.2 | `apps/server/src/main.rs` (`DEFAULT_ADDRESS`); `frontend/web/playwright.config.ts` (`baseURL`, `webServer.url`) | `main::tests::default_address_is_loopback_only`; Playwright; default production smoke | 20127 loopback local contract only |
| T0.3 | `Cargo.lock`; `frontend/web/package-lock.json`; package manifests | Manifest hashes; Cargo offline/locked check/test/build; frontend check/build | Existing dependency state only; no install/audit/release scan |
| T0.4 | `apps/server/src/security.rs` (`CliTokenVerifier`) | `cli_token_rejects_missing_empty_forged_and_duplicate_values`; `cli_token_accepts_only_the_opaque_configured_value` | Unit primitive only, not sensitive DB-route wiring |
| T0.5 | `security.rs` (`SecretEnvelope`); `storage.rs` (`SyntheticExternalKey`, export/import) | AEAD nonce/round-trip/tamper/wrong-key/version tests; encrypted export/import and atomic failure tests | Synthetic in-memory contract only |
| T0.6 | `storage.rs` (`StorageProjection`, export/import format) | `export_omits_plaintext_secret_and_mitm_field`; `normal_public_import_always_preserves_target_mitm_state`; `response_projection_is_boolean_only` | No real settings/export route |
| T0.7 | `security.rs` (`Resolver`, save/use, redirect-chain validators) | SSRF private/special-use, unresolved, resolver, public control, redirect, relative/limit tests | No transport integration, connect pinning, DNS-rebinding defense, or probe |
| T0.8 | `security.rs` private path helpers; `storage.rs` backup helper | Mode, symlink/traversal, per-level directory, collision, failpoint, rename/durability tests | Unix-host helper evidence; TOCTOU/platform/umask/live integration open |
| T0.9 | `api.rs` chat route; `main.rs` feature/default wiring; dashboard Svelte route | API route auth/schema/default-unavailable tests; `security-compatibility.spec.ts`; default smoke | Synthetic JSON fixture; no provider/SSE/parity |
| T0.10 | `api.rs` (`AliasService`, `/api/models/alias`) | `alias_put_get_share_state_and_support_same_and_overwrite`; auth/input/not-found test | Argument order + in-memory route only; historical `/api/models` and `alias == model` case deferred |

### Revised G1–G8

| Gate | Revised definition | Evidence | Status before final validation |
|---|---|---|---|
| G1 | T0.1–T0.10 policy direction plus revised Rust/SvelteKit scope explicitly accepted | 2026-12-07 policy records; exact 2026-12-08 acceptance in §1 | **CLOSED (revised scope)** |
| G2 | Every revised-scope claim has a synthetic local fixture or is explicitly deferred | Matrix above; Rust/API/Playwright tests | **CLOSED (revised scope)** |
| G3 | Historical static, executed runtime, and unresolved/deferred evidence are partitioned | §§1, 5, 6 and immutable audit references | **CLOSED (revised scope)** |
| G4 | Retrospective deviations fully registered and explicitly accepted on 2026-12-08 | §2 register and sequencing amendment | **CLOSED only for revised scope**; original temporal gate unmet |
| G5 | Applicable synthetic security regressions pass; production-only categories remain OPEN and are not represented as tested | Cargo tests + Playwright + default smoke logs | **CLOSED (revised scope)** |
| G6 | New Rust/SvelteKit baseline is reproducibly identified; historical inventory/contracts are deferred rather than claimed | Snapshot manifest; T0.1 row | **CLOSED (revised scope)**; original parity gate superseded |
| G7 | Per-task status is reconciled to revised scope and named follow-up phases | This matrix; §7; plan/progress amendments | **CLOSED (revised scope)** |
| G8 | No parity/security/deployment claim exceeds its evidence | Limitations in §§2, 6, 7; independent reviewer inspected the complete closure snapshot and performed read-only safety/consistency checks | **APPROVED 2026-12-08 for revised-scope closure only**; original production/historical gate remains unmet/superseded |

## 4. Lockfile and authorization reconciliation

- At target HEAD, `Cargo.lock` and `frontend/web/package-lock.json` are both tracked committed files.
- The evaluated working tree has authorized dirty dependency-resolution changes in `Cargo.lock` (the implementation adds/resolves Rust dependencies). The frontend package lock is tracked-clean.
- Locked validation uses that dirty Cargo lock and the clean committed frontend lock. Therefore base HEAD alone cannot identify the evaluated dependency graph.
- No `npm ci`, dependency reinstall, registry fetch, advisory scan, provider probe, or DNS probe is part of this closure.
- The old T0.3 “no lockfile/no execution” wording is retained as a historical record of that documentation task. The dated amendment, manifest, and logs describe current state.
- The 2026-12-08 user instruction authorizes the already-present implementation, local/offline testing, and revised closure. A later instruction authorizes the coordinator—not this subagent—to make a local commit after valid closure/review. This subagent does not stage or commit.

## 5. Evidence partitions

### 5.1 Historical static evidence

The immutable `audit/**` tree describes the historical Node baseline at the audit branch/commit above. Its route/provider inventory counts and static findings remain useful as migration inputs, but counts are not behavior and are not parity. No audit file was edited.

### 5.2 Executed runtime/build evidence

Every command below was personally run in this closure session after snapshot capture. Each primary log starts with the exact command and ends with `EXIT_CODE=<n>`; the server-output companion is process stdout only and is linked to smoke log 11.

| Log | Exact command | Kind | Exit / supported count |
|---|---|---|---|
| `01-git-diff-check.log` | `git diff --check` | static diff validation | 0; no whitespace errors |
| `02-cargo-fmt-check.log` | `cargo fmt --check` | compile-independent formatting check | 0 |
| `03-cargo-check-default.log` | `cargo check --workspace --offline --locked` | compile-only | 0; dev profile completed |
| `04-cargo-test-default.log` | `cargo test --workspace --offline --locked` | executed Rust tests | 0; 47 library + 1 binary = **48 passed**, 0 failed; 0 doc tests |
| `05-cargo-check-fixture.log` | `cargo check --workspace --offline --locked --features server/e2e-fixture` | compile-only fixture configuration | 0; dev profile completed |
| `06-cargo-test-fixture.log` | `cargo test --workspace --offline --locked --features server/e2e-fixture` | executed Rust tests under fixture feature | 0; 47 library + 1 binary = **48 passed**, 0 failed; 0 doc tests |
| `07-frontend-check.log` | `npm run check` (cwd `frontend/web`) | Svelte/type diagnostics | 0; **0 errors, 0 warnings** |
| `08-frontend-build.log` | `npm run build` (cwd `frontend/web`) | production frontend build | 0; SSR 140 modules, client 182 modules, prerender/static adapter completed |
| `09-playwright-release.log` | `npm run test:e2e` (cwd `frontend/web`) | executed browser tests against compiled fixture-feature Rust release server | 0; actual suite **2 passed**, 0 failed |
| `10-tool-versions.log` | `cargo --version`; `rustc --version`; `node --version`; `npm --version`; Playwright binary `--version`; `python3 --version`; `/bin/zsh --version` | tool metadata | 0; cargo/rustc 1.99.1, Node 26.14.0, npm 11.21.3, Playwright 1.65.2, Python 3.14.2, zsh 5.9 |
| `11-production-default-release-smoke.log` | `INVOCATION: /bin/zsh /private/var/folders/q8/sp5k2qj52mq4kr14cjsjz6h00000gn/T/opencode/routrix-default-smoke.zsh`; the full smoke script and embedded Python supervisor plus their syntax-check results are between `SCRIPT_BEGIN`/`SCRIPT_END`; execution output is between `EXECUTION_OUTPUT_BEGIN`/`EXECUTION_OUTPUT_END` | compiled default-production runtime smoke | 0; precheck free, `cargo build --release --offline --locked` exit 0, `READY_FILE_PRESENT=1`, explicit `HEALTH_HTTP_STATUS=200` and `HEALTH_BODY=ok`, anonymous/forged/fixture credential each `503` with zero synthetic markers, `SUPERVISOR_STOP_REASON=stop_marker`, `SUPERVISOR_SERVER_EXIT=-15`, `SUPERVISOR_EXIT_CODE=0`, unique `mktemp` work dir removed, post-cleanup port free |
| `11-production-default-server-output.log` | stdout/stderr from the server owned by the supervisor started by log 11 (target `$ROOT/.grimoire/evidence/20261208-mvp0-revised-scope/11-production-default-server-output.log`) | companion runtime output | loopback-only listen line; lifecycle/exit governed by log 11 |
| `12-post-edit-validation.log` | `CHECK_VALIDATION_LOGS=0 /bin/zsh /private/var/folders/q8/sp5k2qj52mq4kr14cjsjz6h00000gn/T/opencode/routrix-evidence-check.zsh`; full script embedded | post-edit evidence checker | 0; paths/links, included hashes/aggregate, primary exit codes, generated-artifact absence, audit status, diff check, and free port passed |
| `13-final-validation.log` | `CHECK_VALIDATION_LOGS=1 /bin/zsh /private/var/folders/q8/sp5k2qj52mq4kr14cjsjz6h00000gn/T/opencode/routrix-evidence-check.zsh`; full script embedded | final evidence checker | 0; repeated all checks and included completed validation log 12 in exit-code verification |

The smoke script never signals the server or the supervisor. A Python supervisor owns the server as an unreaped direct `subprocess.Popen` child, records `SERVER_PID`/`SERVER_START`/`SUPERVISOR_PID` in a READY file, polls for a STOP marker, then terminates and waits on only that owned child object (escalating to `kill` on the same object) and exits; a 60-second max lifetime is the safety backstop. The smoke script only writes the STOP marker, polls supervisor liveness read-only, and `wait`s to reap it. Because the supervisor owns and has not reaped the child, the child PID cannot be reused before signaling. The smoke script also never signals the supervisor.

`12-post-edit-validation.log` and `13-final-validation.log` each embed the full exact checker script (`/bin/zsh /private/var/folders/q8/sp5k2qj52mq4kr14cjsjz6h00000gn/T/opencode/routrix-evidence-check.zsh`) with its `/bin/zsh -n` result and record the explicit checks: path/link resolution, manifest hashes and aggregate `a15cd269fad5c771a759b5afb968d3c627ff0e60bbab2e6fd695dc8045881fa9`, explicit `EXIT_CODE=` in primary logs, no generated binaries in the evidence directory, clean `git status` for `audit/`, `git diff --check`, and port 20127 free. Each run creates a unique `mktemp -d` directory after validating its path, cleans it exactly once from a single EXIT trap, and installs separate HUP/INT/TERM traps that exit 129/130/143 immediately. `12` invokes `CHECK_VALIDATION_LOGS=0`; `13` invokes `CHECK_VALIDATION_LOGS=1`, validates completed log 12, and receives its own trailing `EXIT_CODE=0` from the capture wrapper after the embedded checker returns.

Compile-only checks are listed separately and are not counted as executed tests. The fixture-feature browser result is not production success. After Playwright, the smoke rebuilt the release binary with default features, proved the fixture credential cannot produce fixture success, requested cooperative supervisor shutdown, verified supervisor/server cleanup, and confirmed no listener remained. No external/provider/DNS probe ran.

### 5.3 Unresolved/deferred evidence

All of the following remain OPEN regardless of synthetic test success:

- production auth/session/re-auth, cookies, limiter, socket/header trust, and CLI verifier wiring to a real sensitive DB export/import route;
- real database, historical schema/migrations, external-key provider, key rotation, permission integration, and live backup/restore;
- provider HTTP transport, redirect-following integration, resolver-to-connect address pinning, DNS-rebinding defense, and any authorized network probe;
- real provider chat, SSE framing/streaming, cancellation/backpressure, durable alias persistence, and historical route handling;
- historical Node route/provider/routing/quota/database behavior and complete parity;
- explicit `alias == model` route regression case;
- race-free filesystem path open, alternate-process-umask test, and non-Unix runtime permission test;
- production cookie flags, forwarded-header trust, and limiter thresholds.

## 6. Known limitations and non-claims

1. The target alias endpoint is `/api/models/alias`; the historical T0.10 endpoint was `PUT /api/models`.
2. Alias route tests exercise idempotent same mapping and overwrite, but not the explicit `alias == model` input case.
3. `CliTokenVerifier` is unit-tested but not wired to any actual DB export/import route.
4. Filesystem helper check/open operations have a documented TOCTOU window; `O_NOFOLLOW` narrows target risk on Unix but does not make ancestor checks atomic.
5. No alternate process umask mutation test was run, and no non-Unix runtime test was run.
6. There is no production cookie, header-trust, limiter, session, or password re-auth implementation.
7. The resolver is synthetic policy input, not provider transport; it does not pin resolution to the connected address and does not solve DNS rebinding.
8. There is no real DB, external key provider, migration, provider, SSE, cancellation, or historical parity implementation.
9. Historical Node files absent from the target are N/A only as source-file edit locations. Their applicable behavior is DEFERRED.
10. Inventory counts are not behavioral parity.
11. Synthetic fixture acceptance is not a waiver for deployment, external exposure, production credentials, migration, provider traffic, or cutover.

## 7. Required named follow-up phases

### Phase P1 — Production Trust Boundary

**Scope:** production auth/session/re-auth/cookies/limiter/header trust and sensitive-route authorization.

**Acceptance criteria:**

- Define and approve session lifecycle, password re-auth, CSRF boundary, cookie flags (`HttpOnly`, appropriate `Secure`, `SameSite`, path/domain), logout/revocation, and expiry.
- Derive client identity from the socket/proxy trust configuration; reject spoofed forwarding/real-IP headers outside explicitly trusted proxies.
- Implement and test limiter thresholds, progressive lockout, reset, concurrency, and spoof resistance.
- Wire the shared CLI-token value verifier into actual DB export/import handlers as a second sensitive-operation gate; test missing/empty/forged/duplicate/mixed JWT+CLI and valid positive controls.
- Run route-level production tests; no synthetic verifier may satisfy this phase.

### Phase P2 — Durable Persistence, Keys, Migrations, and Backup

**Scope:** real DB/schema, external key management, migrations, permission integration, and backup/restore.

**Acceptance criteria:**

- Reconcile and implement the approved historical schema/migration contract with transactional, versioned forward migration and rollback/preserve-on-failure fixtures.
- Select and approve a production external-key provider; define provisioning, least privilege, rotation, loss/recovery, and audit behavior without storing keys beside ciphertext.
- Integrate envelope encryption/redaction with real credential rows and settings routes; migrate existing data safely and test mixed old/new states.
- Apply 0700/0600 and symlink-safe creation to real DB/WAL/backup/export paths; address or explicitly accept race-free open requirements per platform.
- Test live backup/restore, fsync durability, failure injection, permissions under an isolated alternate-umask process, and supported non-Unix platforms.

### Phase P3 — Provider Outbound Transport and SSRF Enforcement

**Scope:** real outbound provider HTTP clients and address-consistent SSRF protection.

**Acceptance criteria:**

- Apply URL policy to every configurable provider URL at save and use boundaries.
- Disable automatic redirect trust; validate every redirect hop and enforce a finite cap.
- Bind validated resolution to the actual connection (or verify the connected peer) so DNS answers cannot change between validation and connect; define rebinding/cache behavior.
- Cover IPv4/IPv6, mixed answers, encoded hosts, proxy behavior, redirects, and DNS rebinding with deterministic authorized transport fixtures.
- No external/internal probe occurs without separate explicit authorization and controlled targets.

### Phase P4 — Production Chat, SSE, Cancellation, Alias Persistence, and Route Migration

**Scope:** real chat/provider execution and durable alias/route behavior.

**Acceptance criteria:**

- Integrate approved providers with authenticated production requests; remove any possibility that a fixture credential enables production behavior.
- Implement and fixture SSE framing, completion/error termination, cancellation propagation, disconnect cleanup, timeout/backpressure, and provider failure mapping.
- Persist aliases transactionally; test `setModelAlias(alias, model)`, explicit `alias == model`, idempotent same mapping, overwrite policy, concurrency, restart persistence, and authorization.
- Decide and implement compatibility for historical `PUT /api/models` versus `/api/models/alias`, including documented migration/deprecation and client tests.
- Decide and test historical basic-chat route handling without treating the synthetic responder as a provider.

### Phase P5 — Historical Compatibility and Cutover

**Scope:** old route behavior and audited historical parity.

**Acceptance criteria:**

- Reconstruct an approved fixture corpus from authorized originals, not inventory counts or assumptions.
- Map every applicable historical route/provider/routing/retry/sticky/capability/quota/schema behavior to implemented, intentionally deferred, or pre-approved deviation status.
- Achieve 100% of mandatory scoped fixtures with separate static/runtime evidence; inventory counts alone never pass.
- Document all remaining deviations before implementation and obtain prior approval.
- Perform a separately authorized cutover/readiness review covering rollback, data migration, observability, security, and deployment exposure.

## 8. Final revised gate disposition

All applicable commands passed against manifest aggregate `a15cd269fad5c771a759b5afb968d3c627ff0e60bbab2e6fd695dc8045881fa9`. Cross-checks confirm that evidence logs have explicit exit codes (with the server-output file explicitly documented as a companion), paths resolve, generated outputs are excluded, included implementation hashes still match, the default server is stopped, and port 20127 is free.

**PASSED (REVISED MVP-0 SCOPE)**

That phrase applies only to the bounded Rust/SvelteKit synthetic MVP-0 scope. The original production/historical gate remains unmet/superseded, and all production risks listed above remain OPEN.

**Independent review: APPROVED 2026-12-08.** Approval followed three bounded evidence-script fix rounds (exact command capture, safer temporary-path/process cleanup, then supervisor-owned child lifecycle and terminating signal traps). The reviewer inspected the complete task snapshot and evidence logs and personally performed read-only consistency/safety checks, including repository status/diff inspection, documentation/evidence linkage and limitation review, manifest hash/aggregate verification, log exit/result inspection, audit immutability, port/listener and process cleanup checks, generated-artifact checks, script syntax/safety inspection, and confirmation that the final release binary is default-feature rather than fixture-enabled. The reviewer relied on the coder-recorded runtime evidence for Cargo tests/checks, frontend check/build, compiled Playwright execution, and the production-default smoke; the reviewer did not independently rerun those suites. The approval declares the complete revised-scope task snapshot safe to stage/commit, not production-ready, historically parity-complete, deployed, exposed, migrated, or cut over.
