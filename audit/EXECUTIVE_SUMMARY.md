# 9Router Reverse-Engineering Audit — Executive Summary

**Audit mode:** static source audit. **Baseline:** branch `audit/reverse-engineering-2026-12-06`, HEAD `1f3117cd4102fa576654301a7d7f7b207361492b`, clean tree before audit. **Scope:** repository source, configuration, and tests/docs; no provider credentials, live upstream calls, secrets, installs, advisory scans, or dynamic exploitation. Evidence labels follow `SOURCE_TRACEABILITY.md`: **V** direct read, **VI** inventory scan, **I** inference, **U** unresolved.

## Bottom line

9Router is a capable local AI routing gateway and Next.js dashboard, not merely an OpenAI proxy. Its compatibility contract is the composition of (1) dashboard/auth middleware, (2) handler-level API-key policy, (3) model/provider registry, (4) account and combo fallback, (5) an OpenAI-centered translation graph, and (6) specialized binary/web executors. The current database is SQLite under `DATA_DIR/db/data.sqlite`; older `db.json`/`usage.json` documentation is historical and must not be used as the runtime description.

**Disposition:** target a Rust gateway + SvelteKit dashboard, with Next.js/Node permitted only as a transitional sidecar while parity is incomplete. Use SQLx for the target SQLite layer. Preserve public `/v1` and management contracts, routing/fallback, streaming, translation, special transports, dashboard, OAuth, and low-maturity features; cutover requires 100% of mandatory scoped fixtures or explicit pre-approved documented deviations. Improve secret handling, URL validation, dependency reproducibility, and route regression coverage first.

## Highest-priority findings

| Severity | Finding | Evidence | Recommended action |
|---|---|---|---|
| High | API-key material is represented as a plaintext `apiKeys.key` database field; provider credential data is JSON in connection rows. | `src/lib/db/schema.js:78-91`; migration `src/lib/db/migrate.js:143-148` | Encrypt at rest with a key outside the DB, redact exports/logs, rotate keys, and explicitly document backup threat model. |
| High | Database export re-auth trusts header **presence** (`x-9r-cli-token`), not validity, inside the handler; a valid dashboard JWT session can bypass intended password re-auth. Unauthenticated bypass is blocked by middleware (`ALWAYS_PROTECTED`). | `src/app/api/settings/database/route.js:9-17,27-33`; `src/dashboardGuard.js:41-51,222-226` | Validate the CLI token (or shared validated-trust primitive) in-handler; add negative tests for forged/invalid/missing values. |
| High | Custom/provider URL persistence and some validation paths do not apply the SSRF guard used by `provider-nodes/validate`. | `src/app/api/provider-nodes/route.js:31-103`; compare `src/app/api/provider-nodes/validate/route.js:65-72` | Parse and allow-list URL schemes/hosts at save and use time; protect loopback, link-local, private, metadata, and redirect targets. |
| Medium | No committed lockfile; declared ranges can resolve different trees, so installed/deployed versions cannot be classified as clean or vulnerable from source alone (**V/U**). Prior advisory results are unreproduced and unconfirmed; retained evidence contains no exact IDs/ranges. | root `package.json`; `.gitignore` | Commit a lockfile, run npm audit/OSV per release artifact, record exact IDs/ranges, pin/update floors, scan runtime downloads. |
| Medium | Settings GET/PATCH and raw DB export can conditionally disclose `mitmSudoEncrypted`; it is AES-256-GCM `iv:tag:ciphertext` under a machine-ID-derived key, not plaintext, and is separate from plaintext API-key/provider-credential finding S-2 (**V**). | `src/app/api/settings/route.js:19-31,42-43,111-113`; `src/lib/db/repos/settingsRepo.js:74-127`; `src/mitm/manager.js:97-100,154-180,194-223`; `src/app/api/settings/database/route.js:14-25` | Remove ciphertext from ordinary responses, return only a configured boolean, define export redaction/policy, and add tests. |
| Medium | Request-detail persistence sanitizes only client request headers; provider/response payload records can retain nested header material. | `src/lib/db/repos/requestDetailsRepo.js:61-68,103-117`; `open-sse/utils/requestLogger.js:72-79` | Recursively sanitize provider/response payloads at the persistence boundary; add tests. |
| Medium | Basic chat frontend posts to `/api/dashboard/chat/completions`, with no matching route found in the route inventory. | `src/app/(dashboard)/dashboard/basic-chat/BasicChatPageClient.js:639` | Add/restore route or change client to the supported API; add an end-to-end dashboard smoke test. |
| Medium | `PUT /api/models` calls `setModelAlias(model, alias)` while the repository expects `(alias, model)`. | `src/app/api/models/route.js:92-116`; `src/lib/db/repos/aliasRepo.js:10-18` | Fix argument order and add a regression test. |

## Architecture at a glance

```mermaid
flowchart LR
  C[OpenAI/Claude/Gemini/Codex client] --> M[Next middleware / dashboardGuard]
  M --> R[src/app/api/v1 routes]
  R --> H[src/sse/handlers/chat.js]
  H --> F[model aliases, combos, account selection]
  F --> K[open-sse/handlers/chatCore.js]
  K --> T[translator graph / passthrough]
  T --> E[provider executor]
  E --> U[upstream provider]
  K --> S[stream/JSON conversion + usage/details]
  S --> C
  D[SQLite repos] <--> M
  D <--> F
```

## Coverage and uncertainty

Verified from current source: 176 `route.js` handlers; 152 registry `.js` files (151 provider modules plus generated `index.js`), of which the generated index has 148 active import/array entries because three modules are commented/hidden; the executor map has 47 entries representing 36 unique executor classes; SQLite schema/version, chat and translation call chain, auth guard, and representative frontend calls. Counts by provider category were source-counted but should be regenerated in CI as registry files change. Inferred from static structure: exact behavior of every provider upstream, deployment proxy topology, and runtime-loaded modules. Unresolved without approved dynamic testing: credential refresh behavior against each provider, live SSE edge cases, SSRF exploitability through all configurable URL fields, and actual deployed dependency versions. Any prior public-advisory results are unreproduced and unconfirmed (**U**) and are not evidence that installed versions are clean or vulnerable. The authoritative 18-item feature evaluation is maintained in [`FEATURE_ROADMAP.md`](./FEATURE_ROADMAP.md); it records per-item source status, user value, complexity, dependencies, priority, and parity disposition without claiming unimplemented capabilities.

This audit is not a runtime feature certification; it does not relax the required 100% parity gate. Inventory counts are not behavioral coverage. The audit-only assessment documented in [`LOCAL_VALIDATION.md`](./LOCAL_VALIDATION.md) is **BLOCKED / NOT EXECUTED (0 tests)**. Explore expanded the safe-by-static-inspection candidate set, but no tests can be run through the assessed existing repository Vitest setup under the current constraints because its local runner/dependency closure is absent; parameterized and loop-generated tests also preclude a single exact aggregate case count from declaration counts (**V/VI/U**). Retained baseline results remain historical inventory evidence (**VI**). No finding or disposition changed. The authoritative 18-row evaluation and its evidence boundaries are in [`FEATURE_ROADMAP.md`](./FEATURE_ROADMAP.md). See `SOURCE_TRACEABILITY.md`, `RISK_REGISTER.md`, and `COMPATIBILITY_TEST_PLAN.md` for corresponding traceability, gates, and next steps.

## Appendix cross-references

- [`API_ROUTE_APPENDIX.md`](./API_ROUTE_APPENDIX.md) — complete 176-route static method/auth/contract inventory (**VI**).
- [`PROVIDER_REGISTRY_APPENDIX.md`](./PROVIDER_REGISTRY_APPENDIX.md) — one row per provider module: 151 modules plus generated `index.js` (152 `.js` files on disk); the generated index has 148 active imports/array entries because three modules are commented/hidden (**VI**).
- [`OAUTH_AUDIT.md`](./OAUTH_AUDIT.md) — per-provider-family OAuth flows, refresh/storage semantics, labeled V/VI/I/U (**V/VI**).

All appendix claims are static; runtime and deployed-version caveats above remain **U**.
