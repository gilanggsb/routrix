# Database and Migration Audit

## Current runtime is SQLite

The authoritative persistence layer is `src/lib/db/`, not `db.json`. `paths.js:5-12` places the database at `DATA_DIR/db/data.sqlite`; legacy files (`db.json`, `usage.json`, `disabledModels.json`, `request-details.json`) are migration inputs only. `localDb.js` and `usageDb.js` are compatibility shims per repository instructions.

## Driver fallback chain

`src/lib/db/driver.js:8-53,84-110` selects:

1. Bun: `bun:sqlite`;
2. Node: `better-sqlite3` (skipped on Bun and Node >=24 due native crash concern);
3. Node >=22.5: `node:sqlite`;
4. `sql.js` pure-JS fallback, whose adapter persists with a 100ms debounced whole-file export and flushes on close/`beforeExit`/SIGINT/SIGTERM (`src/lib/db/adapters/sqljsAdapter.js:20-39,102-112`).

All bound strings pass through NUL-byte stripping (`driver.js:60-81`). Adapter state is global to survive Next hot reload (`:4-6`). Schema migration runs after adapter initialization (`:102-104`).

## Schema version 2

`schema.js:6-159` declares `SCHEMA_VERSION=2`, SQLite WAL/NORMAL pragmas, foreign keys and busy timeout (`:8-16`), and tables:

- `_meta(key,value)`;
- `settings(id=1,data)`;
- `providerConnections(id,provider,authType,name,email,priority,isActive,data,createdAt,updatedAt)`;
- `providerNodes(id,type,name,data,createdAt,updatedAt)`;
- `proxyPools(id,isActive,testStatus,data,createdAt,updatedAt)`;
- `apiKeys(id,key,name,machineId,isActive,createdAt,accessRestricted,accessAllow)`;
- `combos(id,name,kind,models,createdAt,updatedAt)`;
- `kv(scope,key,value)`;
- `usageHistory` with provider/model/connection/API key/endpoint/tokens/cost/meta;
- `usageDaily(dateKey,data)`;
- `requestDetails(id,timestamp,provider,model,connectionId,status,data)`.

JSON columns retain flexible provider-specific state. `apiKeys.key` is a unique plaintext-looking field in schema, a material security concern.

## Migration strategy

`migrate.js`:

- creates `_meta`, reads version, runs ordered versioned migrations in transactions (`:56-76`);
- additive-syncs missing tables/columns/indexes (`:78-109`);
- takes pre-schema backup when `backupSchemaVersion < SCHEMA_VERSION` before mutations (`:227-244`);
- imports legacy JSON once when DB is fresh, backs up files, imports inside a transaction, asserts row counts for principal collections (`:111-170,255-289`);
- records `.migrated-from-json` marker and retains legacy files;
- aborts/rolls back when row counts do not match, preserving JSON for retry (`:17-39,269-283`).

Versioned migration `001-initial.js:5-13` creates the declarative schema. The schema comments explicitly require a version bump for structural changes. Destructive changes require a migration file; additive changes can auto-sync.

## Correctness and operational assessment

**Strengths:** portable adapters; transaction-wrapped version chain; backups; row-count assertions; idempotent creation/indexes; NUL safety; WAL/busy timeout.

**Risks:** SQL.js persistence/debounce may have different durability/locking behavior than native drivers; its adapter exports and rewrites the whole DB file after a 100ms quiet period and flushes on close/signals (`src/lib/db/adapters/sqljsAdapter.js:20-39,102-112`); JSON blobs limit query/index integrity; API keys/provider credentials in DB exports are high-impact; DB file/backup permissions are not visibly forced to `0600` in `paths.js:14-17`; migration reads legacy files from DATA_DIR and leaves copies, increasing retention.

## Migration compatibility requirements

- **MUST PRESERVE:** table names, JSON shape, one-time migration marker semantics, schema version/backup behavior, row-count abort, legacy import mappings, repository APIs.
- **MUST REIMPLEMENT:** transaction/error semantics in any Rust storage layer; backup/export format; concurrent adapter initialization.
- **IMPROVE:** encrypt secret columns/exports, set DB and backup permissions explicitly, add integrity checks for all collections, add migration fixtures for every historical version, bound usage/request-details retention.
- **IMPROVE (non-breaking):** normalized analytics read models may be added, but existing JSON data and provider-specific extension compatibility remain **MUST PRESERVE** unless an explicit approved migration/deviation exists.

## Unresolved

Current `backup.js` and all repository retention policies were not exhaustively exercised. No live database was opened; no user data was read. Confirm permission behavior in deployment and test restore/rollback with synthetic data only (**U**).

## Related audit evidence

- HTTP persistence consumers and static contracts: [`API_ROUTE_APPENDIX.md`](./API_ROUTE_APPENDIX.md) (**VI**).
- Provider credential storage and OAuth refresh/redaction: [`PROVIDER_REGISTRY_APPENDIX.md`](./PROVIDER_REGISTRY_APPENDIX.md), [`OAUTH_AUDIT.md`](./OAUTH_AUDIT.md) (**V/VI**).
