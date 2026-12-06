# Architecture Audit

## Verified request architecture

```mermaid
sequenceDiagram
  participant Client
  participant Guard as dashboardGuard/proxy
  participant Route as /api/v1/* route
  participant App as src/sse/handlers/chat
  participant Core as open-sse chatCore
  participant Tr as translator
  participant Ex as executor
  participant DB as SQLite
  participant Up as upstream
  Client->>Guard: HTTP request
  Guard->>Route: public LLM path + local/API-key policy
  Route->>App: parse modality/chat request
  App->>DB: settings, aliases, combos, credentials
  App->>Core: provider/model + credentials
  Core->>Tr: detect source/target, normalize/translate
  Core->>Ex: execute stream or JSON
  Ex->>Up: provider-specific wire request
  Up-->>Ex: response/events
  Ex-->>Core: response + format
  Core-->>Client: converted SSE/JSON
  App->>DB: usage/request details and account state
```

The canonical chat entry is `src/app/api/v1/chat/completions/route.js` into `src/sse/handlers/chat.js:38-188`, then `handleSingleModelChat:194-400`, then `open-sse/handlers/chatCore.js:66-550`. The route supports multiple client formats despite the OpenAI-looking path; endpoint format overrides are computed at `chat.js:346-348` and `open-sse/translator/formats.js`.

## Runtime layers

1. **HTTP wrapper:** `custom-server.js:49-73` makes peer identity less spoofable and adds internal trust markers; `:80-125` handles h2c downgrade.
2. **Guard:** `src/dashboardGuard.js:22-94,211-288` distinguishes public LLM paths, always-protected routes, local-only routes, protected management APIs, dashboard JWT, and CLI token.
3. **Application handlers:** `src/sse/handlers` parse body and dispatch chat, embeddings, image, audio, search, fetch, systemone, and video flows.
4. **Routing state:** settings, provider connections/nodes, aliases, combos, proxy pools, keys, usage and request details are repository-backed.
5. **Engine:** `chatCore` detects formats, selects transport, applies normalization/token savers, invokes executor, retries refresh, translates response and records lifecycle.
6. **Provider edge:** registry definitions are config-driven; specialized executors handle protocols that are not regular OpenAI-compatible HTTP.

## Auth domains (must remain distinct)

- **Dashboard JWT:** `auth_token`, HS256, 24-hour expiry (`src/lib/auth/dashboardSession.js:33-69`).
- **Dashboard/password re-auth:** password verification for sensitive operations (`:76-84`).
- **CLI token:** machine-derived token checked by middleware (`src/dashboardGuard.js:7-20`).
- **LLM API key:** remote public LLM paths accepted by middleware and optionally required by handler settings (`dashboardGuard.js:145-165`; `chat.js:77-88`).
- **Local/loopback:** custom-server stamped peer headers and origin checks (`dashboardGuard.js:115-138`).

Do not collapse these into a generic “auth” label in compatibility or a Rust rewrite.

## Routing and failure boundaries

`handleChat` performs JSON parsing (400 on invalid JSON), API key policy (401), model validation (400), key access checks, bypass handling, combo expansion and capacity adapters. Single-model execution selects credentials, refreshes token, invokes core, and classifies whether errors should rotate accounts (`chat.js:275-398`). Core returns upstream-derived errors or gateway 502/499 paths (`chatCore.js:430-525`), while no credentials is 404 and all-rate-limited is 503 (`chat.js:281-297`).

## Architectural strengths

- Clear app/engine boundary and specialized executor fallback.
- Explicit stream controller/disconnect cancellation.
- Config-driven provider/model metadata and translator registration.
- Account errors separated from request-scoped errors for safer fallback.
- DB driver abstraction supports Node, Bun and pure-JS fallback.

## Architectural concerns

- A large dynamic surface (176 route handlers, generated registries, lazy runtime modules) increases compatibility drift risk.
- Global fetch/proxy patching and process-level background jobs require lifecycle tests in Next dev, standalone, Node, and Bun modes.
- Sensitive data crosses request logging, DB export, provider credential, and usage paths; the data classification boundary should be explicit.
- **Public operational port differs between package scripts (20127) and deployment documentation (20128).**
- The authoritative 18 requested capabilities cross routing, usage, observability, security, storage, and distributed-state boundaries. Their individual source status and parity disposition are in [`FEATURE_ROADMAP.md`](./FEATURE_ROADMAP.md); unresolved rows must not be presented as implemented.
- Sticky sessions and capability-based routing already exist partially and are baseline compatibility obligations, while multi-node ownership remains unresolved.

## Disposition

**MUST PRESERVE:** guard ordering, endpoint-vs-handler auth, model/combo/account fallback, existing sticky/capability behavior, stream cancellation, translator registry semantics, provider-specific executors, status/error shapes. **IMPROVE:** central route contracts, structured lifecycle interfaces, secret boundary, observability, and lockfile. **MUST REIMPLEMENT only after fixtures:** the target is a Rust gateway plus SvelteKit dashboard using SQLx for SQLite; cutover requires 100% of mandatory scoped contracts or explicit approved deviations. Existing Next.js may remain only as a transitional Node sidecar/dashboard while parity work is incomplete, not as the target architecture. The proposed `apps/*`, `crates/*`, and `frontend/web` ownership/dependency boundaries are evaluated in [`RUST_ARCHITECTURE.md`](./RUST_ARCHITECTURE.md); they are target units and are not implemented in this repository (**I/U**).

## Related audit inventories

- Full static route/method/auth/contract table (176 handlers): [`API_ROUTE_APPENDIX.md`](./API_ROUTE_APPENDIX.md) (**VI**).
- Provider registry one-row-per-provider table: 151 provider modules plus generated `index.js` = 152 `.js` files; generated index has 148 active imports/array entries because three modules are commented/hidden: [`PROVIDER_REGISTRY_APPENDIX.md`](./PROVIDER_REGISTRY_APPENDIX.md) (**VI**).
- OAuth flow, token refresh, and credential storage semantics: [`OAUTH_AUDIT.md`](./OAUTH_AUDIT.md) (**V/VI**).

These are static source inventories; runtime/deployed-version behavior remains **U**.
