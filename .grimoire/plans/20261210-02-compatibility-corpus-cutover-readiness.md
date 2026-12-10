<!-- plan
status: done
phase: 1 of 1
-->
# Plan: P5 Historical 176-Route Compatibility Corpus and Cutover Readiness Review

_Approved by user (`"gas"`) on branch `feat/initial-skeleton` (Gates #1–#4 approved: Option A targeted core compatibility closure, `T0.10` fix & core routes, SSRF-guarded authenticated `/v1/web/fetch`, honest `T0.11` cutover gate posture)._

**Goal:** Close core compatibility route gaps (`T0.10` alias fix, `count_tokens`, `/v1/web/fetch`, resource CRUDs), prove them with a deterministic golden compatibility corpus, and produce a complete 176-route parity & `T0.11` cutover-readiness audit without claiming unverified parity.
**Branch:** feat/initial-skeleton
**Approach:** **Option A (Targeted Core Compatibility Closure + Full 176-Route Cutover Matrix + T0.11 Readiness)** — implement safe, dependency-free compatibility endpoints natively in `apps/server` while formally cataloging every transitional/OS/SaaS-coupled route (CLI tools, OAuth browser flows, tunnels, pxpipe, headroom, media/video, OIDC/SAML) as explicit pre-cutover deviations. Rejected: Option B (doc-only report leaves approved core items like `T0.10` `PUT /api/models` and `/v1/messages/count_tokens` unimplemented).
**Assumptions:** Staying on branch `feat/initial-skeleton`; zero external network probes or host OS process spawning in tests; `requireLogin` stays `true` by default on production server config unless explicitly configured otherwise (`T0.9` fail-closed boundary preserved).
**Out of scope:** Implementing transitional sidecar/host-process/external-browser routes (`/api/cli-tools/*`, `/api/oauth/*`, `/api/tunnel/*`, `/api/pxpipe/*`, `/api/headroom/*`, `/api/mcp/*`, `/api/media-providers/*`, `/api/v1/{embeddings,audio,images,videos,search,systemone}`, `/api/auth/{oidc,saml,reset-password}`, `/api/shutdown`, `/api/version/*`, `/api/proxy-pools/*-deploy`). These remain explicitly classified as deferred/deviation items until follow-up authorization.
**Security:**
- `/v1/web/fetch` SSRF bypass via unpinned/private fetch -> covered by T1 & T2 reusing `OutboundClient::execute` SSRF guard.
- `/api/keys*` or `/api/providers*` exposing plaintext secrets on CRUD `GET`/`PUT`/`DELETE` responses -> covered by T1 & T2 redaction assertions (`seal_sensitive_json_fields` + metadata-only projection).
- Unauthenticated `GET /api/usage/*` or `PUT /api/models` mutations without CSRF/Origin -> covered by T1 & T2 auth/CSRF precedence tests.
**Previous phase:** `.grimoire/plans/20261210-01-provider-execution-streaming-metering.md` (committed at `a756451`)
**Next phase:** `.grimoire/plans/20261210-03-sveltekit-core-management-ui.md` (done)
**Created:** 2026-12-10 08:42 (WIB)
**Updated:** 2026-12-10 09:30 (WIB)

## Open approval gates before execution

1. **Core compatibility scope vs transitional exclusions (Option A vs Option B):** Confirm implementing native core compatibility endpoints listed in T1 inside `apps/server`, while formally logging all remaining host-process/OAuth-browser/tunnel/headroom/pxpipe/media/SSO routes from the 176-route appendix as explicit `DEFERRED` / deviation entries rather than implementing sidecar proxies here.
2. **Compatibility aliases & `PUT /api/models` bug fix (`T0.10`):** Confirm fixing `PUT /api/models` to call `set_alias(alias, model)` (not `(model, alias)`), adding `/api/keys` + `/api/keys/{id}` (metadata-only projection), `/api/providers` CRUD (reusing save-boundary SSRF + encryption), `/v1/messages/count_tokens` (`ceil(chars / 4)`), `/v1/responses/compact`, `/v1/models/info`, `/v1beta/models`, and `/api/health`.
3. **SSRF-guarded `/v1/web/fetch` contract:** Confirm enabling `POST /v1/web/fetch` (+ `/api/v1/web/fetch`) strictly authenticated by active `apiKey` (`401` otherwise) and routed through P3 `OutboundClient` (`http`/`https` public IPs only, no internal/metadata access, bounded response body).
4. **Formal `T0.11` Cutover Gate Posture:** Confirm classifying the cutover readiness report honestly as `NOT_READY_FOR_FULL_LEGACY_CUTOVER` (or `CORE_RUST_READY_WITH_EXPLICIT_DEVIATIONS`) with every unported historical route mapped one-for-one from `audit/API_ROUTE_APPENDIX.md`, rather than claiming 100% legacy 176-route parity.

## Tasks

### [x] T1. Core compatibility endpoints, CRUD completions & T0.10 alias fix (`db.rs`, `api.rs`)

- Waits on: Gates #1, #2, #3
- Files: `apps/server/src/db.rs` (edit), `apps/server/src/api.rs` (edit)
- Interface:
  - DB helpers (`db.rs`): `delete_alias`, `list_provider_connections_redacted`, `get_provider_connection_redacted`, `delete_provider_connection`, `delete_provider_node`, `delete_combo`, `list_proxy_pools`, `get_proxy_pool`, `delete_proxy_pool`, `delete_api_key`, `list_request_details_sanitized`. (Zero plaintext secrets returned on list/get helpers.)
  - Routes (`api.rs`):
    - Public/API-key routes: `POST /v1/messages/count_tokens` (+ `/api/v1/...`), `POST /v1/responses/compact` (+ `/api/v1/...`), `GET /v1` (+ `/api/v1`), `GET /v1/models/info` (+ `/api/v1/...`), `GET /v1beta/models` (+ `/api/v1beta/models`), `POST /v1/web/fetch` (+ `/api/v1/web/fetch`).
    - Management/health routes: `GET /api/health` (`204 No Content`), `GET /api/settings/require-login` (`200 {requireLogin: true}`), `GET/PUT /api/models` + `DELETE /api/models/alias`, `GET/POST /api/keys` + `GET/PUT/DELETE /api/keys/{id}`, `GET/POST /api/providers` + `GET/PUT/DELETE /api/providers/{id}`, `PUT/DELETE /api/provider-nodes/{id}`, `GET/PUT/DELETE /api/combos/{id}`, `GET/POST /api/proxy-pools` + `GET/PUT/DELETE /api/proxy-pools/{id}`, `GET /api/usage/stats`, `GET /api/usage/history`, `GET /api/usage/request-details`.
- Test: `db::tests::compatibility_crud_redaction_and_delete_roundtrip`, `api::tests::compatibility_core_endpoints_enforce_t010_count_tokens_web_fetch_ssrf_and_crud_auth`
- Edge cases:
  - `PUT /api/models` swaps check -> `{"alias":"fast","model":"gpt-4o"}` stores alias `"fast"` -> `"gpt-4o"`, never inverted (`T0.10`).
  - `POST /v1/messages/count_tokens` malformed JSON -> `400`; valid JSON -> exact `ceil(character_count / 4)`.
  - `POST /v1/web/fetch` missing API key -> `401`; private/metadata URL -> `400 UnsafeUrl` before dial.
  - `GET /api/providers` / `GET /api/keys` -> NEVER emit `apiKey`, `accessToken`, `refreshToken`, or raw key strings.
- Verify: `cargo fmt --check && cargo test -p server db --offline --locked && cargo test -p server api --offline --locked`

### [x] T2. Deterministic 176-route golden compatibility corpus (`apps/server/tests/compatibility_corpus.rs`)

- Waits on: T1, Gates #1, #2, #3
- Files: `apps/server/tests/compatibility_corpus.rs` (new)
- Interface:
  - Embedded machine-checked inventory & contract fixture runner against `audit/API_ROUTE_APPENDIX.md`: asserts all native routes pass request/auth/CSRF/status/redaction/translation golden contracts, asserts every non-native route ID/path from the 176-route appendix is explicitly accounted for in a typed disposition table (fail-test if any route from `API_ROUTE_APPENDIX.md` is silently missing from the disposition matrix!).
  - Verifies `/api/v1/messages/count_tokens`, `/v1/web/fetch` SSRF block, `/api/models` T0.10 ordering, `/api/providers` save SSRF + encryption roundtrip, `/api/proxy-pools` save SSRF, `/api/settings` `mitmSudoConfigured` redaction, `/api/settings/database` strict re-auth + atomic rollback, and `/v1/{chat/completions,messages,responses,models}` error matrix (`400`/`401`/`403`/`404`).
- Test: `compatibility_corpus_covers_all_176_routes_and_enforces_native_contracts`
- Edge cases:
  - Any drift between `audit/API_ROUTE_APPENDIX.md` route list and the Rust disposition manifest fails the test immediately.
  - No external network socket or host process spawned in `compatibility_corpus.rs`.
- Verify: `cargo fmt --check && cargo test -p server --offline --locked --test compatibility_corpus`

### [x] T3. Cutover readiness matrix, `T0.11` exit gate audit & final full verification

- Waits on: T1, T2, Gate #4
- Files: `.grimoire/evidence/P5-176-route-cutover-matrix.md` (new), `.grimoire/plans/decisions/T0.11-mvp0-exit-gate.md` (update status/evidence section preserving historical baseline section), `.grimoire/plans/20261210-02-compatibility-corpus-cutover-readiness.md` (edit), `.grimoire/progress.md` (edit)
- Interface:
  - Complete 176-route table mapping each historical route to `NATIVE_VERIFIED` (with test reference), `INTENTIONAL_SECURITY_CHANGE` (`T0.2`–`T0.10`), or `DEFERRED_OUT_OF_CORE` (sidecar/CLI/OAuth/tunnels/media/SSO) plus exact `T0.11` G1–G8 assessment separating `RUNTIME_VERIFIED`, `STATIC_HISTORICAL`, and `OPEN_DEFERRED`.
  - Independent code & readiness review (`research` subagent) + fix round until `APPROVED`.
- Test: cross-check script/corpus assertion ensuring 176/176 route entries match `P5-176-route-cutover-matrix.md`, plus full workspace verification (`cargo fmt --check`, `cargo test --workspace --offline --locked`, `cargo test --workspace --features server/e2e-fixture --offline --locked`, `npm --prefix frontend/web run check && npm --prefix frontend/web run build`, `test:e2e`, `test:e2e:production-auth`).
- Edge cases:
  - Honest status gate: do NOT mark full legacy cutover passed while `DEFERRED_OUT_OF_CORE` routes remain; explicitly record what is verified for core Rust gateway vs deferred.
- Verify: `cargo fmt --check && cargo test --workspace --offline --locked && cargo test --workspace --features server/e2e-fixture --offline --locked && npm --prefix frontend/web run check && npm --prefix frontend/web run build`

## Review focus

- 100% accounting of all 176 historical routes in `audit/API_ROUTE_APPENDIX.md` with zero silent drops.
- Strict separation of API-key routes (`/v1/*`) vs session+CSRF management routes (`/api/*`), and zero plaintext credentials returned on `/api/providers*` or `/api/keys*`.
- Honest `T0.11` gate accounting: no inflated parity claim for deferred sidecar/OS/browser routes.
- Zero regressions on P1–P4 tests, `test:e2e`, and `test:e2e:production-auth`.
