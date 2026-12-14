# Routrix

## Development

Install frontend dependencies and browser support once:

```sh
cd frontend/web
npm install
npx playwright install chromium
```

Run the frontend development server:

```sh
cd frontend/web
npm run dev
```

Build the static frontend and run the production Rust server on `127.0.0.1:20127`:

```sh
cd frontend/web && npm run build
cd ../..
cargo run --release -p server
```

Run validation and the production-server end-to-end test:

```sh
cargo fmt --check
cargo check --workspace
cargo test --workspace
cd frontend/web
npm run check
npm run build
npm run test:e2e
```

## API Key Limits & Quotas

Admins can configure per-API-key limits (`dailyTokenLimit`, `monthlyTokenLimit`, `lifetimeTokenLimit`, `rpmLimit`, `concurrentLimit`) from `/dashboard/keys` or `PUT /api/keys/{id}` (all default to `null` / unlimited).

- **Scope & excluded endpoints:** Limits apply to keyed inference requests across `/v1/chat/completions`, `/v1/messages`, `/v1/responses`, `/v1/responses/compact`, model aliases, and keyed `/api/dashboard/chat/completions`. Unkeyed admin dashboard chat preserves existing behavior. Non-inference/utility endpoints (`/`, `/v1`, `/v1/models*`, `/v1beta/models`, `/v1/messages/count_tokens`, `/v1/web/fetch`, and `/api/*` management routes) are excluded.
- **Rolling RPM & concurrency (single-process):** `rpmLimit` uses a rolling 60-second window and `concurrentLimit` holds a permit across upstream execution and downstream JSON/SSE body EOF or cancellation cleanup. The default `MemoryLimiter` runs in a single server process and resets runtime RPM/concurrency counters on restart.
- **Future shared backend contract:** The `Limiter` / `Lease` abstraction in `apps/server/src/features/keys/limiter/` is backend-independent and assumes any future shared backend (e.g., Redis) implements atomic admission, lease expiry/TTL for crashed workers, and explicit async `release()` without awaiting inside `Drop`.
- **UTC token quotas & soft-cap behavior:** Token quotas enforce committed reported `prompt + completion` tokens from SQLite (`apiKeyUsage`) using **UTC** calendar boundaries (`YYYY-MM-DD` daily, `YYYY-MM` monthly, `*` lifetime) and admission-time attribution. Quotas are **soft caps** checked before upstream dispatch: concurrent in-flight requests can overshoot, and missing or pruned `usageHistory` rows cannot substantiate historical lifetime totals. Usage persistence or quota-read failures surface explicit `503` errors (`usage_persistence_failed` / `quota_unavailable`) rather than silent bypass.
