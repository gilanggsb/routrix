# Compatibility Disposition and Golden Test Plan

## Evidence and disposition rules

Evidence labels are **V** = direct source read, **VI** = inventory scan, **I** = inference, and **U** = unresolved. Dispositions are **MUST PRESERVE**, **MUST REIMPLEMENT**, **IMPROVE**, and **EXPLICIT APPROVED DEVIATION**. “Experimental,” “optional,” or low-maturity status describes feature maturity only; it never authorizes silent omission from parity scope.

## Strict parity obligation

Cutover requires **100% of mandatory scoped fixtures and contracts to pass**. A deviation is acceptable only when its exact behavior, user impact, replacement or removal plan, and approver are documented before cutover. A route/provider/format inventory count is a discovery seed (**VI**), not behavioral coverage (**U**). Partial percentages, including 95%, are insufficient.

## Compatibility matrix

| Surface | Disposition | Notes / evidence |
|---|---|---|
| `/v1/chat/completions` (OpenAI in/out) | MUST PRESERVE | Status/error contract in `API_COMPATIBILITY.md` (**V**) |
| `/v1/messages` (Claude in/out) | MUST PRESERVE | Includes count_tokens (**V**) |
| `/v1/responses` (+compact) | MUST PRESERVE | Forced SSE→JSON behavior (**V**) |
| `/v1/models*` | MUST PRESERVE | Alias resolution; fix `PUT /api/models` argument order first (`src/app/api/models/route.js:92-116`) (**V**) |
| `/v1/embeddings`, `/v1/audio/*`, `/v1/videos/*`, `/v1/images/generations` | MUST PRESERVE | Media modality shapes (**VI/U**) |
| `/v1/search`, `/v1/web/fetch` | MUST PRESERVE | SSRF guard semantics (**V**) |
| `/v1/systemone` / smart routing | MUST REIMPLEMENT | Existing behavior; fixture and evaluation parity required (**V/U**) |
| Auth model (JWT/CLI/API-key/local) | MUST PRESERVE | Keep layers distinct; fix S-1 first (**V**) |
| Settings response/export security | IMPROVE without contract regression | Redact conditional `mitmSudoEncrypted` ciphertext; preserve only intended non-secret settings contract (**V**) |
| Streaming framing + disconnect cancel | MUST PRESERVE | Byte-level fixtures (**V/U**) |
| Translator graph (`FORMATS` has 13 labels) | MUST REIMPLEMENT | Labels are not 13 distinct wire protocols; prove direct-route and pivot behavior by fixtures (**V/U**) |
| Special wire executors (Kiro/Cursor/CommandCode/Bedrock/Windsurf/web) | MUST REIMPLEMENT | Executor wire decoding plus request/response normalization/translation need recorded-stream fixtures (**V/U**) |
| Registry metadata/quirks | MUST PRESERVE | Generated-index discipline (**V/VI**) |
| SQLite schema v2 + migration | MUST PRESERVE schema; IMPROVE secrets/perms | Additive sync rules (**V**) |
| Legacy JSON import | MUST PRESERVE until approved retirement | Row-count abort semantics (**V**) |
| Combo fallback/round-robin/sticky/smart/fusion | MUST REIMPLEMENT | Existing behavior; concurrency/evaluation gaps require fixtures (**V/U**) |
| Capacity adapters / modality stripping | MUST REIMPLEMENT | Existing behavior; capability matrix fixtures (**V/U**) |
| RTK/headroom/caveman/ponytail/custom/REA/pxpipe | MUST PRESERVE | Preserve fail-open/opt-out semantics; isolation may improve implementation (**V/U**) |
| Basic chat page | MUST PRESERVE OR EXPLICIT APPROVED DEVIATION | Current route appears broken; fix or approve documented removal, never silently omit (**V/VI/U**) |
| MITM/tunnel/pxpipe/headroom services | MUST PRESERVE OR EXPLICIT APPROVED DEVIATION | Low/runtime-unverified maturity does not waive parity (**VI/U**) |
| Browser/web executors | MUST PRESERVE OR EXPLICIT APPROVED DEVIATION | External-UI dependency does not waive parity (**V/U**) |
| Cloud sync / updater | MUST PRESERVE OR EXPLICIT APPROVED DEVIATION | Maturity/necessity may be evaluated, but omission requires approval (**VI/U**) |
| OIDC/SAML | MUST PRESERVE; IMPROVE validation | Operator-configured; hardening must retain approved contracts (**V/U**) |
| Docker/compose | IMPROVE | Pin provenance; resolve bind/port contract (**V**) |

## Golden fixture strategy

1. **Corpus capture (current Node baseline):** use synthetic requests and mocked providers; record raw client request, detected format label, normalized/translated request, executor wire bytes, translated SSE/JSON response, status codes, and headers. No live credentials.
2. **Fixture format:** `tests/golden/<endpoint>/<case>/` with `request.json`, `upstream.mirror` (bytes), `expected-response.sse|json`, and `meta.json` (format labels, provider, model, strategy, normalization allowances).
3. **Mock upstream:** local HTTP/2 and raw TCP servers replay `upstream.mirror`; assert output byte-identical except explicitly documented nondeterministic fields such as generated IDs/timestamps.
4. **Cases per endpoint:** happy path; streaming/non-streaming; forced SSE→JSON; tool calls/dedup; thinking; multimodal; 400/401/403/429/500/502/529; account and combo fallback; round-robin/sticky/smart/fusion/capacity; empty content; disconnect; token savers on/off; per-key restrictions.
5. **Special transports:** Kiro EventStream, Cursor protobuf, CommandCode NDJSON, Bedrock EventStream/SigV4, Windsurf gRPC-web, browser/web adapters, Ollama, Gemini/Antigravity envelopes, and Codex Responses continuity. Test both executor wire decoding and surrounding normalization/translation.
6. **Dashboard/management:** fixtures for all mandatory scoped routes and pages, including settings GET/PATCH ciphertext redaction, OAuth lifecycle mocks, tunnels, cloud/updater, and low-maturity panels.
7. **Parity gate:** run identical contract fixtures against the baseline and candidate implementation; require 100% pass or a pre-approved documented deviation per failed contract.

## Authoritative 18-feature acceptance gates

The per-item status and disposition are in [`FEATURE_ROADMAP.md`](./FEATURE_ROADMAP.md). These are gates, not claims that unresolved capabilities exist:

- **Adaptive routing (items 1-6):** deterministic clock-controlled fixtures for circuit state, health decay, retry/idempotency budgets, latency/cost inputs, quota reset, fallback order, cancellation, and concurrent state ownership.
- **Existing routing behavior (items 7-8):** sticky sessions and capability-based routing are existing/partial behavior and therefore require baseline-vs-candidate parity fixtures, including session keys, tie-breaking, synthetic capacity models, capability matrices, modality stripping, and multi-worker semantics.
- **Financial and diagnostic controls (items 9-13):** atomic budget denial under concurrency; credential-free replay; dry-run proof of zero upstream side effects; reproducible benchmark metadata; and redacted, correlated routing decision traces.
- **Telemetry and accountability (items 14-15):** propagation/sampling/export failure tests plus actor/event/retention/tamper and recursive-redaction tests. Ordinary request logs do not satisfy the audit-log gate.
- **Recovery and scale (items 16-17):** versioned, validated, restrictive-permission, atomic backup/restore fixtures; and multi-node lease/clock/partition/recovery tests, or an explicit approved single-node limitation.
- **Security controls (item 18):** a control-by-control matrix for auth domains, secrets, SSRF/redirects, trusted proxy behavior, rate limits, auditability, and adversarial regression cases. A bundle label is not evidence of coverage.

## Local validation status

The audit-only local validation record is [`LOCAL_VALIDATION.md`](./LOCAL_VALIDATION.md). Its status is **BLOCKED / NOT EXECUTED (0 tests)**: Explore expanded the safe-by-static-inspection Category A set, but declaration counts cannot be collapsed into one exact generated-case total because it includes parameterized and loop-generated tests (**V**). No tests can be run through the assessed existing repository Vitest setup under the current constraints because the local runner/dependency closure is absent (**VI/U**). Retained baseline results are pre-existing evidence (**VI**), not a fresh run. This adds no runtime compatibility evidence, does not convert static inventory into behavioral proof, and does not change the 100% baseline-versus-candidate parity gate.

## CI plan

- Node contract suite imports route handlers directly; integration coverage exercises middleware and handler authorization together.
- Candidate Rust gateway and SvelteKit dashboard run the same contracts; a transitional Node sidecar runs only sidecar-specific contracts.
- Registry snapshot detects inventory drift but never counts as behavior proof.
- Schema migration fixtures cover versions 0→2, synthetic legacy JSON, row-count abort, native SQLite, and the sql.js 100 ms debounced whole-file export caveat (`src/lib/db/adapters/sqljsAdapter.js:20-39,102-112`) (**V**).
- Security regressions cover forged/invalid CLI token, conditional `mitmSudoEncrypted` response disclosure, raw export policy, SSRF, header stripping, cookie flags, limiter thresholds, and alias round-trip.
- Dependency/advisory gate runs only after a committed lockfile exists. Prior advisory results are unconfirmed; exact IDs/ranges must come from reproducible release output, not this audit (**U**).
- Frontend smoke exercises every mandatory scoped page with mocked APIs; broken baseline behavior is either repaired and specified or recorded as an approved deviation.

## Cutover exit criteria

- **100%** of mandatory scoped fixtures and contracts pass across API, routing, translation, executors, persistence, OAuth, and dashboard.
- Every remaining deviation has explicit pre-cutover approval and documentation: contract, rationale, user impact, owner, approver, and migration/removal plan.
- Zero unapproved divergence in status, headers, error text, stream framing, state transitions, persistence, or security boundaries.
- SQLite read/write and migration parity, including databases created by the Node baseline.
- Performance budgets pass without relaxing behavioral parity.
- Runtime/deployed-version caveats remain **U** until tested against the actual release artifact.

## Audit fixtures and inventories

Use [`API_ROUTE_APPENDIX.md`](./API_ROUTE_APPENDIX.md) as the 176-route discovery seed (**VI**), [`PROVIDER_REGISTRY_APPENDIX.md`](./PROVIDER_REGISTRY_APPENDIX.md) as the 151-provider-module discovery seed (148 actively imported/indexed; three commented/hidden) (**VI**), and [`OAUTH_AUDIT.md`](./OAUTH_AUDIT.md) for mocked flow, refresh-rotation, deduplication, and redaction cases (**V/VI**). These counts do not establish behavioral coverage (**U**). The authoritative 18-item evaluation and its feature-specific fixture gates are documented in [`FEATURE_ROADMAP.md`](./FEATURE_ROADMAP.md); unresolved status is not permission to omit a required behavior.
