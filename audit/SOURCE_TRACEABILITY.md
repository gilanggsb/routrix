# Source Traceability Report

## Traceability method

Findings map to files/lines read from the working tree at HEAD `1f3117cd4102fa576654301a7d7f7b207361492b` on branch `audit/reverse-engineering-2026-12-06`. Labels: **V** = verified by direct read this session; **VI** = verified by inventory scan (counts/grep) this session; **I** = inferred from structure/subagent evidence, requires source re-check; **U** = unresolved.

## Core chat path

| Claim | Location | Label |
|---|---|---|
| handleChat parse/400/401/model checks | `src/sse/handlers/chat.js:38-94` | V |
| Key access enforcement | `chat.js:96-101` | V |
| Combo strategies incl. fusion/sticky/smart | `chat.js:110-166`, `194-262` | V |
| Capacity adapter solo path | `chat.js:169-188` | V |
| Account loop, 404/503 semantics | `chat.js:275-299` | V |
| Refresh + projectId + settings propagation | `chat.js:300-360` | V |
| Request-scoped Claude classification | `chat.js:364-370` | V |
| Antigravity quota lock; markAccountUnavailable; fallback | `chat.js:372-398` | V |
| Format detection & transport matching | `open-sse/handlers/chatCore.js:79-115` | V |
| Provider thinking override | `chatCore.js:117-129` | V |
| Stream/JSON decision rules | `chatCore.js:146-170` | V |
| Passthrough & codex reasoning normalization | `chatCore.js:177-217` | V |
| Translation failure 400; tool dedup | `chatCore.js:218-245` | V |
| Token savers & REA/caveman/ponytail/custom/pxpipe | `chatCore.js:288-343` | V |
| Cache anchoring | `chatCore.js:345-347` | V |
| Executor dispatch + proxy options | `chatCore.js:349-429` | V |
| 499/502 error paths | `chatCore.js:430-453` | V |
| 401/403 refresh + retry; rotating RT | `chatCore.js:455-501` | V |
| Upstream error parse + resetsAtMs | `chatCore.js:503-526` | V |
| Forced SSE→JSON / non-stream / stream branches | `chatCore.js:530-551` | V |
| Continuity strip | `chatCore.js:46-64` | V |

## Translation engine

| Claim | Location | Label |
|---|---|---|
| Formats enum (13 entries) | `open-sse/translator/formats.js:2-16` | V |
| Endpoint detection | `formats.js:18-32+` | V (head read) |
| Direct route + OpenAI pivot | `translator/index.js:106-131` | V |
| Thinking/session capture, Kiro exception | `index.js:88-143` | V |
| Claude finalization & trailing user turn | `index.js:151-156` | V |
| Claude cloaking quirk | `index.js:158-169` | V |
| Response translate + tool restore | `index.js:184-251` | V |
| initState fields incl. Responses state | `index.js:258-314` | V |
| Static import list of translators | `index.js:321-343` | V |

## Executors/registry

| Claim | Location | Label |
|---|---|---|
| 47-entry executor map including aliases; 36 unique executor classes; DefaultExecutor fallback | `open-sse/executors/index.js:39-98` | V |
| Registry index auto-generated: 148 active imports/array entries; 151 provider modules and 152 `.js` files including index, with three modules commented/hidden in index | `open-sse/providers/registry/index.js:1-307`; registry directory | VI |
| Category counts 94/25/20/7/5 | grep over registry | VI |
| authType counts 123/18/14/5 | grep over registry | VI |
| Provider appendix model-count method: root provider `models` only; nested modality-config models reported separately | all 151 `open-sse/providers/registry/*.js` provider modules; `PROVIDER_REGISTRY_APPENDIX.md` | VI/V |
| Claude registry transport/quirks/oauth shape | `registry/claude.js:1-95` | V |

## Database

| Claim | Location | Label |
|---|---|---|
| SCHEMA_VERSION=2; pragmas; 11 tables | `src/lib/db/schema.js:6-159` | V |
| Driver chain & Node>=24 skip; NUL safety | `src/lib/db/driver.js:8-95` | V |
| Migration: versioned chain, additive sync, backups, legacy JSON import, row-count abort, marker | `src/lib/db/migrate.js:11-297` | V |
| Paths/legacy files | `src/lib/db/paths.js:5-13` | V |
| Migration 001 bootstrap | `migrations/001-initial.js:5-13` | V |

## Security/auth

| Claim | Location | Label |
|---|---|---|
| JWT HS256/24h/cookie flags; secret 0600; default password | `src/lib/auth/dashboardSession.js:9-70,82-83` | V |
| Guard public prefixes/protected lists/local-only | `src/dashboardGuard.js:22-94` | V |
| Loopback/origin logic; via-proxy | `dashboardGuard.js:96-139` | V |
| CLI token validation | `dashboardGuard.js:7-20` | V |
| Deny-by-default /api; dashboard JWT; tunnel host block | `dashboardGuard.js:233-288` | V |
| custom-server header strip/stamp; h2c; bg refresh | `custom-server.js:13-47,49-73,80-125` | V |
| settings/database isCliRequest presence-only | `src/app/api/settings/database/route.js:9-17,27-33` | V |
| provider-nodes create lacks assertPublicUrl | `src/app/api/provider-nodes/route.js:31-103` | V |
| provider-nodes/validate uses assertPublicUrl | `src/app/api/provider-nodes/validate/route.js:2,65-72` | V |
| providers/validate branches fetch w/o guard | `src/app/api/providers/validate/route.js:113-195` | V |
| login default-password remote block | `src/app/api/auth/login/route.js:58-88` | VI (grep) |
| no committed lockfile / ignored package-lock | root `package.json`; `.gitignore` | VI |
| DB/backup dirs lack explicit restrictive mode | `src/lib/db/paths.js:14-17` | V |
| Settings GET/PATCH return `mitmSudoEncrypted` when stored; PATCH input strip does not redact response | `src/app/api/settings/route.js:19-31,42-43,111-113` | V |
| `getSettings` returns unfiltered settings JSON; update is read-merge-write | `src/lib/db/repos/settingsRepo.js:74-127` | V |
| MITM password stored as AES-256-GCM `iv:tag:ciphertext`, key machine-ID-derived with fixed-salt fallback | `src/mitm/manager.js:97-100,154-180,194-223` | V |
| DB export returns raw DB including stored settings | `src/app/api/settings/database/route.js:14-25`; settings table/repository | V |
| OIDC discovery fetch of configured issuer; JWKS verify | `src/lib/auth/oidc.js:51-72,212-224` | V |
| OIDC/SAML deployment impact remains unresolved | callback/network configuration | U |

| SAML `validateInResponseTo: "never"` + conditional InResponseTo check | `src/lib/auth/saml.js:90-103,148-159` | V |
| login limiter progressive lockout; trusted peer IP only | `src/lib/auth/loginLimiter.js:4-8,49-63` | V |
| requestDetails sanitize only request.headers; retention config | `src/lib/db/repos/requestDetailsRepo.js:61-68,103-117,141-167` | V |
| requestLogger keeps full headers (masking disabled) | `open-sse/utils/requestLogger.js:72-79,130-173` | V (grep/segment read) |
| web/fetch + search SSRF guards | `src/sse/handlers/fetch.js:17,86`; `open-sse/handlers/search/callers.js:32,91` | V (grep-anchored) |
| Docker build args (mirror/registry), EXPOSE 20128, compose public bind | `Dockerfile:2-5,11-30,102`; `docker-compose.yml:6-17` | V |

## Frontend

| Claim | Location | Label |
|---|---|---|
| Dashboard page list | `src/app/(dashboard)/dashboard` listing | VI |
| Basic chat broken endpoint | `BasicChatPageClient.js:639` | VI |
| Provider card fetch map | `dashboard/providers/[id]/page.js:229-582`; `ModelsCard.js:128-188`; `GenericCliToolCard.js:100-291` | VI |
| 306 fetch sites | repo grep | VI |
| PUT /api/models alias argument order vs repo signature | `src/app/api/models/route.js:92-116`; `src/lib/db/repos/aliasRepo.js:10-18` | V |
| `/api/models/alias` route uses expected argument order | `src/app/api/models/alias/route.js:17-34` | V |

## Authoritative 18-feature traceability

[`FEATURE_ROADMAP.md`](./FEATURE_ROADMAP.md) is the authoritative row-by-row evaluation. The following groups explain the evidence boundary; they do not certify unimplemented features.

| Requested feature group | Source anchor | Label / boundary |
|---|---|---|
| Intelligent retry | `src/sse/handlers/chat.js:275-398`; `open-sse/handlers/chatCore.js:455-526`; `open-sse/services/accountFallback.js:9-13,29-75` | V for current refresh/retry/fallback; broader policy U |
| Quota-aware scheduling | `src/sse/handlers/chat.js:372-398`; quota/usage jobs | V for partial quota/reset behavior; general scheduler U |
| Sticky sessions | `src/sse/handlers/chat.js` session identity and sticky strategy paths | V for existing/partial behavior; multi-worker ownership U |
| Capability-based routing | `src/sse/handlers/chat.js:169-188`; `open-sse/handlers/chatCore.js:185-195` | V for existing adapters/detection/stripping; complete capability parity U |
| Config backup/restore | `src/lib/db/migrate.js:227-244`; `src/app/api/settings/database/route.js`; `src/lib/db/*` | V for partial backup/export/import mechanisms; safe config-only restore contract U |
| Advanced security controls | `src/dashboardGuard.js`; `src/lib/auth/loginLimiter.js`; URL guards and security findings | V for individual current controls/gaps; unified requested suite U |
| Circuit breaker | `src/sse/handlers/chat.js:372-387`; `open-sse/services/accountFallback.js:130-239` | V partial Antigravity strike/reset and cooldown/lock behavior; general closed/open/half-open breaker U |
| Health scoring | Router/account inventory | VI absent; availability/cooldown are not scoring |
| Intelligent retry | `src/sse/handlers/chat.js:275-398`; `open-sse/handlers/chatCore.js:455-526`; `open-sse/services/accountFallback.js:9-13,29-75,130-239` | V implemented |
| Latency-aware routing | `src/lib/db/repos/requestDetailsRepo.js:112`; usage UI; `src/sse/handlers/chat.js:110-166,275-398` | V latency capture; VI absent from selection |
| Cost-aware routing / spend budgets | `src/app/api/pricing/route.js`; usage persistence; router selection paths | V post-hoc pricing/usage; VI absent routing/enforcement |
| Request replay | request details plus `/api/translator/{load,translate,send}` | V manual translator debugger; VI no stored-request replay contract |
| Dry-run / provider benchmarking | 176-route inventory; provider/model test routes | VI absent dry-run and benchmark subsystem; one-shot tests are not benchmarks |
| Routing decision trace | `open-sse/utils/requestLogger.js:72-79,130-173`; routing branches | V ad-hoc logs; VI no structured end-to-end trace |
| OpenTelemetry / security audit logs | dependency, route and storage inventories | VI absent; ordinary logs are not OTel or administrative audit logs |
| Multi-node support | process-local routing/refresh state | V process-local limitation; VI no distributed coordination surface |

## Inferred/unresolved items (I/U)

- Whether persisted provider/response payload records actually contain header/credential material in practice: sanitization gap is verified; presence of secrets is not proven (I).
- Prior advisory/audit outputs were not independently reproduced and are unconfirmed; exact IDs/version ranges are unavailable in retained source evidence, so no clean/vulnerable installed-version conclusion is supported (U).
- The authoritative 18-item evaluation, including conservative source status and parity disposition for each item, is in [`FEATURE_ROADMAP.md`](./FEATURE_ROADMAP.md). Unimplemented or unresolved capabilities remain labeled **U**; this is not an implementation claim.
- Exploitability of S-1/S-4/S-6/S-8 under specific deployments: requires authorized dynamic testing (U).
- Exact upstream provider wire behavior for every executor: requires recorded traffic fixtures (U).
- Deployed dependency tree versions in real installations: no lockfile; not resolvable statically (U).

## Local validation evidence boundary

[`LOCAL_VALIDATION.md`](./LOCAL_VALIDATION.md) records an audit-only assessment with status **BLOCKED / NOT EXECUTED (0 tests)**. Direct source inspection expanded Category A across RTK, deduplication, schema/thinking, regression, and provider URL/header data candidates (**V**); parameterized and loop-generated tests mean declaration counts are not one exact concrete-case total. Repository inventory found no local installed Vitest/dependency closure for the assessed setup (**VI/U**), while the retained baseline summary and known-failure catalogue remain pre-existing inventory evidence (**VI**). No runtime behavior was established, no finding changed, and no retained baseline result is represented as fresh evidence.

## Reproduction commands

```bash
git rev-parse HEAD                 # 1f3117cd...
find src/app/api -name route.js | wc -l        # 176
ls open-sse/providers/registry | wc -l          # 152 files = 151 modules + index; index has 148 active imports/array entries
grep -rh 'category: *"' open-sse/providers/registry/*.js | sort | uniq -c
sed -n '1,120p' src/sse/handlers/chat.js
sed -n '1,130p' src/lib/db/schema.js
```

## Audit appendix cross-links

The complete route evidence is [`API_ROUTE_APPENDIX.md`](./API_ROUTE_APPENDIX.md), provider evidence is [`PROVIDER_REGISTRY_APPENDIX.md`](./PROVIDER_REGISTRY_APPENDIX.md), and OAuth flow/refresh/storage evidence is [`OAUTH_AUDIT.md`](./OAUTH_AUDIT.md) (**V/VI**).
