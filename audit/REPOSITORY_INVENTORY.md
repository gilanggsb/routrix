# Repository Inventory

## Baseline and restrictions

- Baseline branch: `audit/reverse-engineering-2026-12-06`
- Baseline HEAD: `1f3117cd4102fa576654301a7d7f7b207361492b`
- Initial working tree: clean; no pre-existing changes adopted.
- Audit writes are restricted to Markdown files under `audit/`.

## Top-level products

| Area | Location | Role | Verified evidence |
|---|---|---|---|
| Dashboard/gateway | `src/`, `custom-server.js`, root `package.json` | Next.js server, APIs, UI, routing gateway | root package; `src/app/api`; `custom-server.js` |
| Routing/translation engine | `open-sse/` | Provider-agnostic request/response engine | `open-sse/AGENTS.md`; executor/translator trees |
| Launcher | `cli/` | Separate npm package for install/start/tray behavior | `cli/package.json` (source inventory) |
| Tests | `tests/` | Independent Vitest ESM package and baseline scripts | `tests/package.json`, `tests/__baseline__` |
| Documentation | `docs/`, `README*`, `open-sse/AGENTS.md` | Architecture and operational claims | source comparison required |
| Build/deployment | `Dockerfile*`, compose files, Next config | Node/standalone image and local deployment | source inventory |

## Counts captured from the current tree

- `src/app/api/**/route.js`: **176** handlers (filesystem count) — expanded per-route in [`API_ROUTE_APPENDIX.md`](./API_ROUTE_APPENDIX.md).
- `open-sse/providers/registry/*.js`: **152** `.js` files = **151 provider modules** + generated `index.js`; the generated index contains **148 active imports/array entries** because three modules are commented/hidden — expanded per-provider in [`PROVIDER_REGISTRY_APPENDIX.md`](./PROVIDER_REGISTRY_APPENDIX.md).
- Tracked files: **2,052** at baseline (`git ls-files` count; includes audit branch state only after initial branch creation).
- Root runtime: package `9router-app`, version `0.5.128`, Node `>=20.18.1`, ESM (`package.json:1-20`).
- Root scripts default to port **20127** (`package.json:9-18`), while README, `.env.example`, `Dockerfile`, and `docker-compose.yml` use **20128** (`README.md:53-135`; `.env.example:10,28,31`; `Dockerfile:67,102`; `docker-compose.yml:7,14`). This is a compatibility/documentation inconsistency requiring one canonical port contract.
- No committed package lock was present; `.gitignore` ignores `package-lock` per repository evidence.

## Source tree map

```text
src/app/(dashboard)/       dashboard pages and components
src/app/api/               route handlers (auth, management, media, /v1, /v1beta)
src/lib/db/                SQLite driver, schema, migrations, repositories, backup
src/lib/oauth/             provider-specific login/import/refresh definitions
src/sse/handlers/          app-side modality and chat entry handlers
open-sse/config/            provider/model/runtime constants
open-sse/providers/         provider definitions, registry, capabilities/pricing
open-sse/executors/        upstream adapters and DefaultExecutor fallback
open-sse/translator/       format graph and stream response conversion
open-sse/rtk/              fail-open token savers and prompt transforms
cli/                       separate launcher package
```

## API route inventory method

The route tree contains groups `/auth`, `/cli-tools`, `/combos`, `/headroom`, `/health`, `/init`, `/keys`, `/locale`, `/mcp`, `/media-providers`, `/models`, `/oauth`, `/pricing`, `/provider-nodes`, `/providers`, `/proxy-pools`, `/pxpipe`, `/settings`, `/shutdown`, `/tags`, `/translator`, `/tunnel`, `/usage`, `/version`, `/v1`, and `/v1beta`. Method declaration scan found 104 GET, 107 POST, 33 DELETE, 9 PUT, 4 PATCH, and 25 OPTIONS declarations; declarations can co-exist in one handler, so these are method occurrences, not unique endpoints.

The full path-to-method inventory should be generated from `find src/app/api -name route.js` plus export parsing on every release. The compatibility-facing subset is documented in `API_COMPATIBILITY.md`; management groups are intentionally separated from public LLM endpoints.

## Runtime/deployment observations

`custom-server.js:49-73` derives peer IP from the socket, strips client forwarding headers, trusts XFF/X-Real-IP only for loopback proxy peers, and stamps internal headers. It also starts background token refresh and contains an h2c downgrade path (`:80-125`). `Dockerfile` builds from `node:22.23.4-alpine` and runs as non-root `node` via su-exec (`Dockerfile:2,92-100`); it exposes 20128 (`:102`). `docker-compose.yml:6-17` publishes `20128:20128` with `HOSTNAME=0.0.0.0`, while package scripts use 20127 — see the port-contract inconsistency in `RISK_REGISTER.md` R-17.

## Inventory limitations

Static counts are point-in-time. Generated registry imports, dynamic route rewrites, Next middleware behavior, lazy runtime downloads, and provider-specific model catalogs can change effective behavior beyond filesystem counts. No secrets or runtime data were read.

## Related audit inventories

- [`API_ROUTE_APPENDIX.md`](./API_ROUTE_APPENDIX.md) — per-route methods, auth classes, static contracts (**VI**).
- [`PROVIDER_REGISTRY_APPENDIX.md`](./PROVIDER_REGISTRY_APPENDIX.md) — per-provider registry metadata (**VI**).
- [`OAUTH_AUDIT.md`](./OAUTH_AUDIT.md) — OAuth providers, routes, services, refresh, storage (**V/VI**).
