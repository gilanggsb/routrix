# Security Audit (Defensive)

## Scope and method

Static, read-only review of authentication, credential storage, header handling, SSRF exposure, rate limiting, dependency supply chain, and deployment posture. No exploitation, no secret values, no live requests. Severity reflects potential impact plus confidence from source; exploitability claims require dynamic validation and are labeled accordingly.

## Authentication model

- Dashboard JWT: HS256, 24h, `auth_token` cookie, httpOnly, SameSite=Lax, secure when HTTPS; secret from `JWT_SECRET` or generated file at `0600` (`src/lib/auth/dashboardSession.js:9-24,33-70`).
- Password verification supports stored bcrypt hash or `INITIAL_PASSWORD`/default `123456` (`:76-84`; `src/app/api/auth/login/route.js:58-62`). Remote login with the default password is blocked (`login route:58-88`).
- CLI token header `x-9r-cli-token` validated against machine-derived token in middleware (`src/dashboardGuard.js:7-20`).
- Public LLM prefixes accept local, CLI token, or API key (`:145-165`); deny-by-default for other `/api/*` (`:233-239`).
- Local-only routes restrict spawn-capable endpoints (`:74-94,214-219`).

### Finding S-1 — Sensitive-route re-auth bypass via header presence (High, static-verified; exploitability conditional)

`src/app/api/settings/database/route.js:9-17` and `:27-33` skip password re-auth when the `x-9r-cli-token` header is **present**, not when it is valid. The handler therefore trusts header presence after middleware authorization. A caller with a valid dashboard JWT can supply an arbitrary value and bypass the route's intended password re-authentication. This is not, by itself, an unauthenticated remote bypass: `dashboardGuard.js:41-51,222-226` requires a valid CLI token or JWT before the handler is reached. Impact is unauthorized export/import by a caller who already passes middleware but should still face password re-auth. Mitigation: validate the token (or rely on a shared validated-trust primitive) in-handler; add tests for forged/invalid/missing values.

### Finding S-2 — API keys and credentials stored/exports unencrypted (High, static-verified)

`src/lib/db/schema.js:78-92` stores API keys plaintext; provider credential JSON lives in `providerConnections.data`. Export endpoint returns full DB (`settings/database/route.js:14-25`). Impact: local file read, backup leak, or export exposure compromises all provider accounts and issued keys. Mitigation: encrypt secret columns with an external key, mask exports, rotate, restrict backup perms, document threat model.

### Finding S-2a — Conditional encrypted MITM password disclosure in settings responses (Medium, static-verified)

`GET /api/settings` and the successful `PATCH` response remove only `password` and `oidcClientSecret`; `...safeSettings` retains `mitmSudoEncrypted` if present (`src/app/api/settings/route.js:19-31,111-113`) (**V**). The PATCH input filter at lines 42-43 prevents caller assignment but does not redact the stored response value (**V**). `settingsRepo` stores and returns the setting in JSON (`src/lib/db/repos/settingsRepo.js:74-127`) (**V**); `manager.js` creates AES-256-GCM `iv:tag:ciphertext` using a SHA-256 key derived from machine ID plus salt, with a fixed-salt fallback when machine-ID lookup fails (`src/mitm/manager.js:97-100,154-180,194-223`) (**V**). Raw database export also contains the settings row (`src/app/api/settings/database/route.js:14-25`) (**V**). This finding is conditional ciphertext disclosure—not proof of plaintext sudo-password compromise—and is separate from S-2's plaintext API-key/provider-credential exposure. Mitigation: omit `mitmSudoEncrypted` from all ordinary API responses, expose only a boolean such as `mitmSudoConfigured`, define/redact export policy, and add GET/PATCH/export tests.

### Finding S-3 — Header sanitation asymmetry in request details (Medium, static-verified; payload exposure conditional)

`src/lib/db/repos/requestDetailsRepo.js:61-68,103-117` sanitizes only `item.request.headers`; `providerRequest`, `providerResponse`, and `response` are truncated and persisted without an equivalent header sanitizer. The current `requestDetail` builder (`open-sse/handlers/chatCore/requestDetail.js:85-103`) normally stores provider bodies, so a secret is not automatically proven to be present, but any nested header-bearing payload can be retained. Mitigation: redact auth-bearing headers recursively at the persistence boundary and add tests for client, provider, and response shapes.

### Finding S-4 — SSRF guard inconsistency (Medium, static-verified)

`provider-nodes/validate` applies `assertPublicUrl` (`src/app/api/provider-nodes/validate/route.js:2,65-72`), but node creation (`provider-nodes/route.js:31-103`) persists arbitrary `baseUrl` with only whitespace/format normalization; `providers/validate` fetches node or user-supplied URLs without the same guard in several branches (`src/app/api/providers/validate/route.js:113-195`). Scenario: operator-configured node pointing at internal services; subsequent validation/model-listing calls issue requests from the server. Impact: internal network probing/credential exfil (SSRF), severity depends on deployment network. Mitigation: validate at save and use; guard redirects; reuse `shared/utils/ssrfGuard.js` everywhere.

### Finding S-5 — No committed lockfile / advisory drift (Medium, verified structurally)

Root `.gitignore` ignores `package-lock.json`; no lockfile is present. Declared ranges (`package.json:22-59,72-75`) can resolve different trees across installs, so static source does not establish installed or deployed versions as clean or vulnerable (**V/U**). Any prior public-advisory or audit result was not reproduced and is **unconfirmed**; it is not retained evidence about this source tree or a deployed artifact (**U**). Exact advisory IDs and affected/fixed version ranges are unavailable in retained source evidence and are therefore not asserted here. Mitigation: commit a lockfile, enable Dependabot, scan each release artifact, and then record exact advisory IDs/ranges from reproducible tool output.

### Finding S-6 — Docker build arg flexibility and public bind (Medium, deployment; directly verified)

`Dockerfile:2-5,11-15,18-30` permits configurable base image, Alpine mirror, and npm registry build arguments. `docker-compose.yml:6-17` publishes `20128:20128` and sets `HOSTNAME=0.0.0.0`; this is a public-interface deployment posture unless the host/network firewall restricts it. This is not proof of an exploitable supply-chain incident. Mitigation: pin image/dependency provenance and digests, default compose binding to loopback where appropriate, and restrict build-arg provenance.

### Finding S-7 — Rate limiting breadth (Low-Medium, partially source-verified)

A progressive in-memory login limiter exists (`src/lib/auth/loginLimiter.js:4-8,31-47`) and keys IP only from the trusted `x-9r-real-ip` header, optional trusted proxy, or a single shared bucket (`:49-63`). No equivalent limits were found for general API/management endpoints in the guard or handler inventory. Mitigation: add per-route limits for auth and export/import endpoints; rely on reverse proxy otherwise.

### Finding S-8 — OIDC/SAML edge behavior (Low-Medium, source-verified; deployment/configuration impact unresolved)

OIDC discovery fetches the operator-configured issuer URL directly (`src/lib/auth/oidc.js:51-72`), and remote JWKS verification uses the configured `jwksUri` (`:212-224`). SAML config sets `validateInResponseTo: "never"` (`src/lib/auth/saml.js:90-103`), while the application conditionally compares the response `InResponseTo` against its state cookie when an expected request ID exists (`:148-159`). These are verified code paths; whether they create exploitable exposure depends on route configuration, IdP behavior, network policy, and the surrounding callback flow. Mitigation: constrain issuer/JWKS destinations, document replay assumptions, and add integration tests for stateful and unsolicited-response cases.

### Finding S-9 — Database/backup file permissions (Low-Medium)

`paths.js:14-17` creates dirs without explicit restrictive modes; DB may inherit umask. Mitigation: create files/dirs with `0600/0700` and fsync-consistent backups.

## Positive controls verified

- Socket-derived IP with forwarding-header stripping and loopback-only trust (`custom-server.js:49-73`).
- Deny-by-default `/api/*` and local-only spawn-capable route list (`dashboardGuard.js`).
- SSRF guard on provider-node validation endpoint and on `/v1/web/fetch` and search paths (`src/app/api/provider-nodes/validate/route.js:65-72`; `src/sse/handlers/fetch.js:17,86`; `open-sse/handlers/search/callers.js:32,91`).
- Fail-closed per-key access enforcement on chat targets (`chat.js:96-101`).
- Login limiter resists XFF spoofing by keying on trusted stamped headers only (`loginLimiter.js:49-63`).
- Headroom credential stripping is described in project material but was not independently source- or runtime-verified in this pass; treat the claim as **unconfirmed (U)** and verify it with synthetic credentials before release.
- JWT secret generation with 0600 mode; secure cookie defaults under HTTPS.
- Default-password remote login block.

## Deployment/operational recommendations

1. Enforce least-privilege bind and loopback defaults; document tunnel exposure.
2. Rotate any credential that transits logs; audit log/trace redaction.
3. Add security regression tests: forged CLI token, SSRF probes, header spoofing, cookie flags, limiter thresholds.
4. Publish threat model distinguishing local single-user mode from remote/tunnel deployments.

## Limitations

No dynamic testing; severities for S-1/S-4/S-6/S-8 depend on deployment and must be validated with authorized tests. No secrets were read or printed; evidence cites file/line only (**U/V**).

## Related audit inventories

- Full static route methods/auth/contracts: [`API_ROUTE_APPENDIX.md`](./API_ROUTE_APPENDIX.md) (**VI**).
- Provider endpoints, auth modes, and OAuth storage/refresh semantics: [`PROVIDER_REGISTRY_APPENDIX.md`](./PROVIDER_REGISTRY_APPENDIX.md), [`OAUTH_AUDIT.md`](./OAUTH_AUDIT.md) (**V/VI**).
