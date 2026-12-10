<!-- plan
status: done
phase: 1 of 1
-->
# Plan: P4 Provider Execution, Protocol Translation, SSE Streaming, and Usage Metering

_User approved plan & Gates #1–#4 on branch `feat/initial-skeleton` (`2026-12-10 07:34 WIB`)._

**Goal:** Deliver real SSRF-safe outbound provider chat execution over `OutboundClient` with OpenAI/Claude/Responses translation, bounded SSE streaming/cancellation, combo/account fallback, `/v1/*` API-key auth, and redacted usage metering.
**Branch:** feat/initial-skeleton
**Approach:** Keep everything inside `apps/server` modules (`auth_v1`, `translate`, `stream`, `metering`) wiring cleanly into `outbound.rs`, `db.rs`, and `api.rs` — minimal crate surface (`tokio-stream`/`bytes` already in `Cargo.lock`) and direct trait boundaries for future multi-crate split if needed. Rejected: splitting into 5 workspace crates now (unnecessary Cargo churn before P5 parity fixtures).
**Assumptions:** Canonical runtime port remains `127.0.0.1:20127`; no live external provider traffic in tests (deterministic local mock HTTP/SSE upstream fixtures only); `/api/dashboard/chat/completions` preserves session+CSRF gate and fails closed (`503`) when unconfigured so existing `production-auth` E2E keeps passing.
**Out of scope:** Proprietary wire codecs (Kiro EventStream, Cursor HTTP/2 protobuf, CommandCode NDJSON, Bedrock SigV4, Windsurf gRPC-web, browser/web cookie executors), OAuth token refresh automation, budgets/OTel/audit-log roadmap expansion, and P5 176-route corpus cutover audit.
**Security:**
- Public `/v1/*` quota spend & restricted-model bypass via missing/spoofed API keys -> covered by T1 (`auth_v1`) & T4.
- Unbounded upstream SSE stream DoS / leaked socket after client disconnect / SSRF bypass in streaming hops -> covered by T2 (`OutboundClient::execute_stream`).
- Plaintext secret leakage in `requestDetails`, usage logs, or upstream error passthrough -> covered by T3 (`sanitize_request_details_json`).
**Previous phase:** `.grimoire/plans/20261209-02-provider-outbound-ssrf.md` (committed at `31ddc25`)
**Next phase:** `.grimoire/plans/20261210-02-compatibility-corpus-cutover-readiness.md` (done)
**Created:** 2026-12-10 07:35 (WIB)
**Updated:** 2026-12-10 08:33 (WIB)

## Open approval gates before execution

1. **P4 protocol scope & core family first:** Confirm implementing **OpenAI Chat (`openai`/`openai-compatible`), Anthropic Messages (`claude`), and OpenAI Responses (`openai-responses`)** through a clean `ProviderFormat` / `Translator` / `Executor` boundary in P4, while deferring specialized binary/JS-coupled transports (Kiro, Cursor, CommandCode, Bedrock SigV4, Windsurf, browser/web) to P5/adapter follow-up.
2. **Public `/v1/*` auth policy (fail closed by default):** Confirm `POST /v1/chat/completions`, `POST /v1/messages`, `POST /v1/responses`, and `GET /v1/models` (plus `/api/v1/*` aliases) require an active stored `apiKey` (`Authorization: Bearer` or `x-api-key`) verified via `ExternalKeyProvider` and checked against `accessRestricted` / `accessAllow`, rejecting unauthenticated requests with `401` even on loopback.
3. **Already-locked streaming helper deps in `Cargo.toml`:** `tokio-stream = "0.1.19"` and `bytes` are already resolved in `Cargo.lock`. Confirm adding `tokio-stream` and `bytes` directly to `apps/server/Cargo.toml` (zero `Cargo.lock` changes; keeps `--offline --locked` intact).
4. **Usage metering & detail sanitization (`S-3` closure):** Confirm persisting `usageHistory`, `usageDaily`, and sanitized `requestDetails` (stripping request AND nested provider/response headers) with session-authenticated `GET /api/usage`.

## Tasks

### [x] T1. Streaming SSRF transport & bounded SSE engine

- Waits on: Gate #3
- Files: `apps/server/Cargo.toml` (edit), `apps/server/src/outbound.rs` (edit), `apps/server/src/stream.rs` (new), `apps/server/src/lib.rs` (edit)
- Interface:
  - `OutboundClient::execute_stream(&self, request: OutboundRequest) -> Result<OutboundByteStream, OutboundError>` and `execute_pinned_stream(...)`: preserves P3 single-resolution IP pinning (`peer_addr()`), TLS SNI, redirect loop (`<= MAX_REDIRECTS`), and cross-origin credential stripping while streaming upstream body frames into a bounded `tokio::sync::mpsc` channel with idle chunk timeout and `max_stream_bytes` limit.
  - `stream::parse_sse_frames` and `stream::collect_forced_sse_to_json`: incremental UTF-8/SSE `event:`/`data:` parser, cancellation token on downstream drop, and forced-SSE aggregation when upstream streams to a JSON caller.
- Test: `outbound_stream_enforces_pinning_idle_timeout_size_cap_and_disconnect_abort`, `sse_parser_handles_split_chunks_done_sentinel_and_forced_json_aggregation`
- Edge cases:
  - Client disconnects mid-stream -> downstream `Receiver` drops -> upstream body task aborts immediately without leaking socket (`disconnect_abort_stops_upstream_pump`).
  - Upstream stalls mid-SSE -> idle chunk watchdog fires `Timeout` and terminates stream cleanly.
  - Split multi-byte UTF-8 / `\r\n` SSE boundaries across TCP chunks -> reassembled losslessly without corruption.
- Verify: `cargo fmt --check && cargo test -p server outbound --offline --locked && cargo test -p server stream --offline --locked`

### [x] T2. Protocol normalization & bidirectional translation (`openai`, `claude`, `openai-responses`)

- Waits on: none
- Files: `apps/server/src/translate.rs` (new), `apps/server/src/lib.rs` (edit)
- Interface:
  - `FormatLabel { OpenAi, Claude, OpenAiResponses }`, `NormalizedChatRequest`, `NormalizedResponse`, `NormalizedStreamDelta` (tools, system messages, thinking content, temperature/max_tokens, stripped `encrypted_content`).
  - `translate_request(from, to, &Value) -> Result<Value, TranslationError>`, `translate_response(from, to, &Value) -> Result<Value, TranslationError>`, `translate_sse_event(from, to, &SseFrame, &mut StreamTranslatorState) -> Vec<SseFrame>`.
- Test: `translate_roundtrip_openai_claude_and_responses_requests_tools_and_streams`
- Edge cases:
  - Malformed JSON / missing `model` or `messages`/`input` -> `TranslationError::InvalidPayload` -> `400 Bad Request`.
  - Unsupported continuity field `encrypted_content` -> stripped before upstream dispatch; never forwarded.
  - Tool-call chunks split across deltas -> synthetic stable `id`/`index` mapping preserved in SSE output.
- Verify: `cargo fmt --check && cargo test -p server translate --offline --locked`

### [x] T3. Provider resolution, combo fallback, API-key guard & usage metering in `db.rs`

- Waits on: T1, T2, Gates #2, #4
- Files: `apps/server/src/db.rs` (edit)
- Interface:
  - `Database::resolve_api_key_for_request(&self, key_provider, raw_key) -> Result<Option<ApiKeyAccessRecord>, DbError>` (constant-time comparison + `isActive` + `accessRestricted`/`accessAllow` model match helper).
  - `Database::resolve_execution_candidates(&self, key_provider, model_or_combo) -> Result<Vec<ExecutionCandidate>, DbError>` (checks `model_aliases` in `kv`, expands `combos` JSON fallback order, joins active `providerConnections` + optional `providerNodes` priority order, decrypts credentials via `ExternalKeyProvider`, fails closed `404` on empty candidates).
  - `Database::record_usage_and_detail(&self, event: &UsageRecordInput)` and `Database::query_usage_summary(&self)` updating `usageHistory`, `usageDaily`, and sanitized `requestDetails`.
  - Helper `sanitize_request_details_json(&mut Value)` stripping recursive `headers`, `authorization`, `x-api-key`, `cookie`, and credential fields from both request and nested response objects (`S-3`).
- Test: `api_key_verification_and_restricted_model_policy`, `combo_fallback_and_alias_resolution`, `usage_recording_daily_rollup_and_detail_header_sanitization`
- Edge cases:
  - Duplicate concurrent usage updates on same `dateKey` -> atomic transaction upsert into `usageDaily`.
  - Disabled/revoked `apiKey` or `providerConnection` (`isActive = 0`) -> never admitted or dispatched.
  - Nested `response.headers.authorization` / `request.headers.x-api-key` -> recursively scrubbed before SQLite write.
- Verify: `cargo fmt --check && cargo test -p server db --offline --locked`

### [x] T4. Gateway execution endpoints, routing fallback & usage API in `api.rs`

- Waits on: T1, T2, T3, Gates #1, #2, #4
- Files: `apps/server/src/api.rs` (edit), `apps/server/tests/provider_execution.rs` (new)
- Interface:
  - Public API-key-authenticated routes: `POST /v1/chat/completions` (+ `/api/v1/chat/completions`), `POST /v1/messages` (+ `/api/v1/messages`), `POST /v1/responses` (+ `/api/v1/responses`), `GET /v1/models` (+ `/api/v1/models`).
  - Dashboard chat execution (`POST /api/dashboard/chat/completions`, session+CSRF only): if credentials/target are configured, executes translated provider request; preserves fail-closed `503` when DB/credentials are absent (keeping existing `production-auth` E2E green).
  - Session-authenticated management routes: `GET /api/usage`, `GET/POST /api/combos`, `GET/POST /api/api-keys` (or minimal key/combo fixture seeding + `GET /api/usage` for usage verification).
  - Execution loop: tries active `ExecutionCandidate`s sequentially with P3 `OutboundClient::execute` / `execute_stream`, rotates on transient `429`/`5xx`/`502` upstream errors, preserves non-retryable `4xx`, enforces `Accept: application/json` forced SSE->JSON fallback, records usage+redacted details on completion/cancellation, and returns `400` (`UnsafeUrl`) before dialing any non-public upstream node.
- Test: local wire mock-server suite in `api.rs` & `tests/provider_execution.rs` covering JSON + SSE streaming across OpenAI/Claude/Responses, forced SSE->JSON, account fallback on 429/502, SSRF block on provider connection `baseUrl`, API-key missing/invalid/restricted `401`/`403`, disconnect cancellation, redacted `requestDetails` + `GET /api/usage` counters, and zero plaintext secrets in HTTP errors.
- Edge cases:
  - Missing/invalid API key or API key sent to `/api/dashboard/chat/completions` -> `401` before body parsing.
  - Restricted API key targeting disallowed model or combo target -> denied (`403`/`400`) before provider dispatch.
  - All candidate accounts fail with `429` -> returns `503` with `Retry-After` / reset metadata, no credential leakage.
- Verify: `cargo fmt --check && cargo test --workspace --offline --locked && cargo test --workspace --features server/e2e-fixture --offline --locked && npm --prefix frontend/web run check && npm --prefix frontend/web run build`

## Review focus

- Strict API-key isolation between `/v1/*` and dashboard session+CSRF routes (`/api/dashboard/*`, `/api/usage`).
- Streaming transport reuses single-resolution P3 IP pinning, redirect controls, timeouts, size caps, and aborts cleanly on client disconnect.
- No plaintext API keys, OAuth tokens, or authorization headers ever written into `requestDetails`, `usageHistory`, `Debug` output, or upstream error responses.
- Existing `test:e2e` and `test:e2e:production-auth` pass unchanged after all P4 edits.
