# Target Rust Gateway and SvelteKit Architecture

## Scope and decision

This document evaluates a **target final state**: a Rust gateway/management backend and a SvelteKit dashboard. The workspace paths named below are proposed target architecture units; `apps/server`, `apps/cli`, `crates/*`, and `frontend/web` do **not** exist as implementations in this repository at the audited baseline. Current source remains the Node/Next.js application under `src/`, `open-sse/`, and `cli/`. A row's disposition is an architecture recommendation, never evidence that a Rust crate or SvelteKit app has been implemented.

A Node sidecar is permitted only as a transitional compatibility boundary for behavior not yet ported, especially browser/web integrations and other JavaScript-runtime-coupled components. It must not become the implicit final gateway. The target must preserve the observable contract of the current SQLite, Open-SSE translation, provider registry, specialized executors, OAuth, dashboard APIs, and background services. See [`COMPATIBILITY_TEST_PLAN.md`](./COMPATIBILITY_TEST_PLAN.md): cutover requires **100% of mandatory scoped fixtures/contracts**, or an explicitly approved and documented deviation before cutover. Counts are discovery evidence, not behavioral coverage. The authoritative requested feature evaluation is in [`FEATURE_ROADMAP.md`](./FEATURE_ROADMAP.md).

## Target end state

```mermaid
flowchart LR
  Client[OpenAI/Claude/Gemini/Codex clients] --> Rust[Rust gateway: axum]
  Browser[Browser] --> Svelte[SvelteKit dashboard]
  Svelte -->|SSR/load/actions + typed HTTP| Rust
  Rust --> Auth[auth and policy boundary]
  Auth --> Route[public /v1 + management APIs]
  Route --> Engine[routing, fallback, capability adapters]
  Engine --> Translate[format normalization/translation]
  Translate --> Exec[executor registry]
  Exec --> Upstream[provider transports]
  Rust <--> DB[(SQLite via SQLx)]
  Rust --> Sidecar[optional transitional Node sidecar]
  Sidecar --> BrowserUpstream[browser/web and JS-coupled integrations]
  Sidecar --> Rust
```

Final-state dependency direction is one-way: SvelteKit calls Rust over versioned HTTP contracts; Rust owns gateway policy, routing, translation, executor interfaces, persistence, OAuth lifecycle, usage, and operational APIs; provider adapters depend inward on Rust domain interfaces; no domain module depends on SvelteKit. A transitional Node sidecar may call Rust's internal adapter API and return normalized results, but Rust remains the contract owner and sidecar removal is a cutover criterion.

## Boundaries and interfaces

| Boundary | Interface contract | Final-state owner | Transitional Node sidecar rule |
|---|---|---|---|
| Client ↔ gateway | `/v1/*` paths, auth, status/error headers, SSE/JSON framing, cancellation | Rust/axum | Node may proxy only during migration; it cannot redefine behavior |
| SvelteKit ↔ Rust | Versioned management API, typed JSON/stream contracts, auth/session handoff, CSRF policy | Rust API + SvelteKit UI | Existing Next APIs can be proxied while fixtures are ported |
| Rust ↔ provider | Internal `Executor` trait: normalized request, credentials reference, transport context, streamed normalized response, typed error | Rust executor layer | Node adapter implements the same internal boundary; raw Node objects do not leak across it |
| Rust ↔ Node sidecar | Versioned localhost/private HTTP or framed IPC; opaque provider adapter payloads; health/version/capability handshake | Rust contract | Transitional only; no unrestricted callback or credential dump |
| Rust ↔ database | Repository interfaces over SQLx transactions; schema/migration compatibility with current SQLite | Rust persistence layer | Sidecar accesses state only through Rust APIs, not an independent write path |
| Rust ↔ observability | Structured tracing fields, redaction policy, request correlation IDs | Rust `tracing` boundary | Sidecar forwards sanitized events, never raw credentials |

## Target workspace-unit boundary evaluation

All rows below are **targets only**. No named target unit is present in this repository unless a future source audit proves otherwise. Current Node/Next/Open-SSE modules provide behavioral evidence and migration inputs, not proof of target implementation.

| Target workspace unit | Role | Ownership / dependency direction | Public interfaces | State / error / async / test boundary | Disposition | Rationale / status |
|---|---|---|---|---|---|---|
| `apps/server` | Composition root and deployable Rust gateway | Depends on all required crates; owns wiring only, while domain crates never depend on it | Public `/v1/*`, management API, health/version, private sidecar handshake | Owns Tokio runtime, shutdown/cancellation, Axum error mapping, integration/contract harness; no domain state hidden in handlers | **TARGET** | Final backend executable; **not implemented here**. Preserve custom-server peer-IP/header trust behavior and 20127/20128 port caveat until canonicalized |
| `apps/cli` | Installer/launcher, local lifecycle, configuration and upgrade client | Depends on versioned server management contract; must not import server internals | CLI commands, process lifecycle, health/version checks, machine-readable exit/output contract | Owns local process state and CLI errors; tests install/start/stop/upgrade without credentials | **TARGET / DEFER** | Replace or interoperate with current `cli/` only after launcher parity; **not implemented here** |
| `crates/compat-api` | HTTP/auth compatibility facade for public and management routes | Depends inward on router/security/storage/usage interfaces; provider crates do not depend on it | Axum routers, extractors, stable DTOs, SSE/JSON response mapping | Request-scoped state; typed public error mapping; cancellation propagation; golden route fixtures | **KEEP / TARGET** | Keeps 176-handler discovery surface from contaminating domain logic; **not implemented here** |
| `crates/router-core` | Model/alias/combo/account selection, fallback, sticky/smart/fusion/capability policy | Depends on abstract registry, account, usage, storage, security policy; never transport/UI | `Router`, route plan/decision, failure feedback, dry-run/trace-safe decision DTO | Owns deterministic routing state machine, not transport I/O; typed policy errors; property/concurrency fixtures | **KEEP / TARGET** | Central parity boundary for existing routing plus evaluated roadmap features; **not implemented here** |
| `crates/provider-registry` | Provider/model/capability/quirk metadata and validation | Data-oriented dependency used by router and adapters; does not depend on executors or apps | Registry lookup/snapshot, typed provider/model/capability descriptors | Immutable/versioned snapshots; validation errors; no async unless loading external signed config; snapshot tests | **KEEP / TARGET** | Preserves generated registry discipline and inventory drift checks; **not implemented here** |
| `crates/provider-adapters` | Outbound provider transports, OAuth-specific wire calls, specialized codecs | Depends on stable domain/protocol/stream interfaces and registry descriptors; never on apps/frontend | `Executor` implementations, capability declarations, normalized stream/error output | Per-request transport state; typed retryability; async cancellation/backpressure; record/replay transport tests | **SPLIT / TARGET** | One crate can begin with internal modules, then split high-risk families if compile/security ownership demands it; **not implemented here** |
| `crates/protocol-translator` | Format detection, normalization, direct/pivot translation, continuity/tool/thinking rules | Depends only on domain schemas and explicit codec helpers; adapters/router consume it | `FormatLabel`, `Translator`, normalized request/response, explicit loss markers | Pure/request-local state where possible; typed translation errors; exhaustive golden and round-trip fixtures | **KEEP / TARGET** | The 13 labels are not 13 distinct wire protocols; direct routes are not presumed lossless; **not implemented here** |
| `crates/stream-engine` | SSE/JSON framing, normalized event flow, watchdog, backpressure and disconnect cancellation | Depends on protocol DTOs and Tokio stream primitives; adapters feed it, compat API consumes it | Stream/event traits, SSE encoder, forced SSE→JSON collector, cancellation context | Owns bounded channels and cancellation; stream errors remain distinct from HTTP mapping; byte-level tests | **KEEP / TARGET** | Prevents framing/cancellation semantics from being duplicated across routes and adapters; **not implemented here** |
| `crates/account-manager` | Credential references, OAuth refresh lifecycle, account selection locks/cooldowns/quota state | Depends on storage/security and provider auth interfaces; router calls it through traits | Account selection, refresh, mark-unavailable, quota/reset and lease contracts | Sensitive state owner; typed auth/account errors; bounded async dedup/locks; clock/concurrency tests | **KEEP / TARGET** | Must define process vs multi-node ownership rather than copy process-local maps; **not implemented here** |
| `crates/storage` | SQLx SQLite repositories, migrations, backup/restore and transaction boundaries | Foundation crate used through repository traits; no dependency on HTTP/frontend/provider transports | Repository traits, transaction unit, schema migration, backup/restore validation | Owns durable state/transactions; typed persistence errors; async SQLx pool; migration/crash/durability fixtures | **KEEP / TARGET** | Target is SQLx, **not rusqlite**; preserve SQLite v2/legacy import and sql.js 100 ms debounced whole-file caveat during transition; **not implemented here** |
| `crates/usage-engine` | Usage/token/cost accounting, retention and prospective budgets | Depends on storage and normalized usage events; router may query policy interface | Usage recorder/query, accounting event, budget decision if approved | Atomic counters/periods; typed accounting errors; async batching only with durability contract; boundary tests | **KEEP / TARGET** | Separates accounting from routing while supporting quota/cost/budget policies without claiming they exist now; **not implemented here** |
| `crates/security` | AuthN/AuthZ policy, secret wrappers/redaction, SSRF/trusted-proxy/rate-limit primitives | Inward foundational policy used by apps and infrastructure crates; must not depend on UI | Principal/policy traits, secret types, URL guard, redactor, trusted-peer context | Owns sensitive policy state; non-leaking errors; async only for identity/JWKS where bounded; adversarial tests | **KEEP / TARGET** | Preserves distinct dashboard JWT, password re-auth, CLI token, LLM API key, and local trust domains; **not implemented here** |
| `crates/rtk-engine` | Fail-open RTK/token-saving transformations and opt-out policy | Depends on normalized protocol structures; called before provider translation/dispatch | Transform trait/result, skip reason, metrics-safe outcome | Request-local mutation/result; errors fail open; CPU bounds; corpus and property tests | **KEEP / TARGET** | Maintains isolation and fail-open semantics for RTK/headroom-related transformations; **not implemented here** |
| `crates/observability` | Structured events, correlation, metrics/tracing facade and redaction enforcement | Used by all units through narrow interfaces; depends on security redaction contract, not domain implementations | Span/event schema, request IDs, sanitized sinks/exporter hooks | No raw-secret state; loss/backpressure policy explicit; async exporter isolated; redaction/schema tests | **KEEP / TARGET** | Enables decision traces/OpenTelemetry later without claiming either is currently implemented; **not implemented here** |
| `frontend/web` | SvelteKit dashboard for operations, settings, providers, usage and diagnostics | Depends only on versioned server HTTP/stream contracts; no direct DB or crate access | Browser routes, forms/actions/loaders, generated API client, session/CSRF contract | Browser/SSR state only; typed API errors; async fetch/stream handling; component and end-to-end fixtures | **TARGET** | Final dashboard; current Next.js is baseline/transitional only. SvelteKit implementation **does not exist here** |

Recommended dependency direction is `apps/server` → compatibility/composition crates → domain interfaces → infrastructure implementations, with `frontend/web` outside the Rust crate graph. Avoid a cyclic “shared” crate: stable DTOs belong with their owning boundary, and secret-bearing types stay in `security`/`account-manager`. `provider-adapters` may be physically split later by transport family, but premature dozens-of-crates fragmentation is deferred until ownership, compile-time, or security isolation evidence justifies it.

## HTTP, async, error, state, and test boundaries

- **HTTP:** `axum` owns routing/extractors/middleware and public response contracts; `hyper` is the underlying HTTP implementation used through axum/reqwest where needed. Preserve trusted proxy/IP handling, auth layer ordering, headers, status text, SSE, and disconnect cancellation.
- **Async:** `tokio` owns bounded tasks, cancellation, timers, backpressure, and concurrency. Do not reproduce process-local Node maps as if they were cross-process coordination; durable locks/stickiness and multi-worker semantics need an explicit state contract.
- **Errors:** `thiserror` defines typed internal/domain/transport errors; `axum` maps them to stable public status/error bodies; provider details are redacted according to the existing contract. No stringly typed cross-boundary error guessing.
- **State:** SQLx owns SQLite pool/transactions and migrations. Keep the current schema/data semantics, including settings JSON compatibility, legacy import, OAuth/provider connection fields, and sql.js's 100 ms debounced whole-file persistence caveat during transition. Ephemeral routing state has a documented owner and concurrency model.
- **Tests:** fixture tests own behavior parity; unit tests cover codecs/normalizers; integration tests cover middleware, route contracts, SQLx migrations, SvelteKit↔Rust APIs, sidecar handshake, and cancellation; record/replay tests cover all specialized transports. Inventory numbers never substitute for tests.

## External crate-by-crate evaluation

| Crate / package | Disposition | Target role and boundary | Rationale / caveat |
|---|---|---|---|
| `axum` | KEEP | Public and management HTTP routing, extractors, middleware, SSE response boundary | Fits typed async Rust HTTP and makes auth/route layering explicit |
| `tokio` | KEEP | Runtime, cancellation, timers, bounded concurrency, streaming tasks | Required for upstream/provider concurrency and backpressure |
| `reqwest` | KEEP | Outbound HTTP(S), streaming provider calls, proxy/TLS configuration | Consistent client, pooling, streaming, and Tokio integration; preserve SSRF/proxy policy |
| `sqlx` | KEEP / TARGET | SQLite pool, compile-checked query boundary where practical, transactions, migrations | Target is SQLx, **not rusqlite**; preserve current SQLite schema/JSON and migration behavior |
| `serde` / `serde_json` | KEEP | Wire/domain JSON models, settings/provider JSON, stable normalization | Explicit structs plus compatibility-preserving `Value` only for extension fields |
| `hyper` | KEEP INDIRECTLY | Lower-level HTTP primitives/streaming integration beneath axum/reqwest | Use directly only where required by h2c, unusual streaming, or connector boundaries |
| `prost` | KEEP WHERE NEEDED | Cursor/protobuf and other protobuf codecs | Codec only; executor normalization/translation remains a separate boundary |
| `aws-smithy-event-stream` | KEEP WHERE NEEDED | AWS EventStream framing/decoding for Kiro/Bedrock-compatible paths | Wire decode is not proof that request/response translation can be omitted |
| `aws-sigv4` | KEEP WHERE NEEDED | SigV4 canonical signing for Bedrock/AWS transports | Test canonical headers, clocks, retries, and redaction |
| `regex` | KEEP | RTK/token-saver and constrained parser behavior | Preserve fail-open and opt-out semantics; benchmark only after parity |
| `tracing` | KEEP | Structured lifecycle logs, spans, correlation, redaction | Must not log credentials, raw authorization headers, or unclassified payloads |
| `thiserror` | KEEP | Typed domain, translation, executor, persistence, and policy errors | Map errors centrally to stable API responses |
| `async-stream` | COMBINE / DEFER | Ergonomic stream construction where axum/Tokio streams are insufficient | Prefer native `Stream`/channels first; add only for clarity at stream boundaries |
| `tower` | KEEP / COMBINE | Middleware layers, timeout, load-shed, retry, concurrency limits | Centralize policy and avoid provider-specific ad hoc middleware |
| `tower-http` | KEEP | Tracing, request IDs, compression/CORS and HTTP middleware as appropriate | Apply security-sensitive headers and body limits deliberately |
| `uuid` | KEEP | Request/stream/tool IDs where stable UUID behavior is required | Preserve current ID normalization allowances in fixtures |
| `bytes` | KEEP | Zero-copy-ish stream/frame buffers and binary codec boundaries | Useful for EventStream/protobuf/gRPC-web and chunked responses |

SvelteKit is the target dashboard framework, not a Rust crate. It owns browser rendering, forms, navigation, and dashboard state; Rust owns authoritative API behavior. `Next.js` remains only the baseline implementation and possible transitional sidecar, never the target dashboard. `rusqlite` is not the target database crate. External crate choices remain subject to reproducible version/advisory review against an actual lockfile and release artifact; this static audit does not establish that any installed version is clean or vulnerable.

## Translation and executor architecture

The translator layer must model format labels separately from wire codecs. The current source has 13 format constants, not 13 distinct protocols and not “12 wire formats × 2.” A direct pair avoids an OpenAI intermediate pivot but does not guarantee losslessness; every pair needs fixtures. Specialized executor decoding (EventStream, protobuf, NDJSON, SigV4, gRPC-web, browser sessions) is distinct from request/response normalization and translation. See [`PROTOCOL_TRANSLATION.md`](./PROTOCOL_TRANSLATION.md).

Recommended Rust interfaces (architecture only, no implementation):

- `GatewayRequest` / `GatewayResponse`: public contract with headers, status, stream events, and cancellation context.
- `FormatLabel` and `Translator`: detection, request normalization, response normalization, direct/pivot route selection, and explicit loss markers.
- `Executor`: capability declaration, request encoding, upstream call, wire decoding, and normalized response stream.
- `Router`: aliases, combos, fallback/round-robin/sticky/smart/fusion, capacity adapters, account selection, refresh/retry, and error classification.
- `Repository`: SQLx transaction boundaries for settings, providers, connections, aliases, combos, usage, details, OAuth state, and migrations.

## Authoritative feature-list impact

The 18 requested capabilities are evaluated individually in [`FEATURE_ROADMAP.md`](./FEATURE_ROADMAP.md). They do not all imply separate crates. Circuit/health/retry/latency/cost/quota/sticky/capability and dry-run policy primarily belong behind `router-core` interfaces; budgets belong at the `usage-engine`/router boundary; replay and provider benchmarking need sanitized operational APIs; routing traces and OpenTelemetry use `observability`; audit logs and advanced controls cross `security`, `storage`, and API policy; backup/restore belongs in `storage`; multi-node support requires explicit shared coordination rather than hidden process-local state. This allocation is a target design, not a claim that those features are implemented.

## Transitional sequencing (not final architecture)

1. Establish baseline fixtures and contract harness against Node; no implementation cutover based on counts.
2. Introduce Rust behind a private/internal route while Node/Next and existing dashboard remain the reference behavior.
3. Port HTTP/auth, normalized default providers, routing, persistence, and translation in fixture-gated slices.
4. Port special wire executors and OAuth/management contracts; keep Node sidecar only for unported JS/browser capabilities.
5. Move the dashboard to SvelteKit against Rust's versioned management API; Node dashboard may coexist only as a temporary migration surface.
6. Remove Node sidecar after 100% mandatory parity or explicit approved deviations, including browser/web, tunnels, RTK/headroom/pxpipe, smart/fusion/capacity/sticky, cloud sync, updater, OAuth, frontend contracts, and any approved requirements from the authoritative 18-item evaluation.

No implementation is proposed here. Final architecture decisions remain conditional on fixture evidence, security review, operational deployment tests, and explicit acceptance criteria for the authoritative 18-item evaluation.

## Verdict

Proceed only as a fixture-gated final-state migration to Rust + SvelteKit. Keep a narrowly scoped Node sidecar during transition where necessary, but do not classify Next.js or rusqlite as target components. Preserve SQLite runtime behavior, settings ciphertext semantics (AES-256-GCM `iv:tag:ciphertext`, not plaintext), sql.js debounce semantics, port-contract caveat (20127 vs 20128), 151 provider modules plus generated registry index (152 `.js` files total; 148 active index imports/array entries because three modules are commented/hidden), 47 executor-map entries including aliases (36 unique executor classes), and all API/provider/OAuth appendices. Those counts are inventory only. No runtime or deployed-version claim is established by this static audit (**U**).
