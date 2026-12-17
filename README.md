# Routrix

A self-hosted, local gateway for AI/LLM APIs. Point your tools at one endpoint and
manage upstream providers, API keys, routing and usage from a single dashboard.

> **Status:** early (`0.1.0`). Expect rough edges and breaking changes.

![License](https://img.shields.io/badge/license-Apache--2.0-blue)

## Features

- **Multiple client formats:** OpenAI Chat Completions (`/v1/chat/completions`),
  Anthropic Messages (`/v1/messages`) and OpenAI Responses (`/v1/responses`). Routrix
  translates between them and the upstream format.
- **Custom providers:** add OpenAI-compatible or Anthropic-compatible endpoints as
  provider nodes.
- **Model aliases and combos:** map a model name to another model, or to a combo
  (fallback by default) of several models.
- **API keys with limits:** per-key model allow-list, daily, monthly and lifetime
  token quotas, requests per minute, and concurrency. See
  [API Key Limits & Quotas](#api-key-limits--quotas).
- **Usage tracking:** stats, history, breakdowns and a live request stream.
- **Dashboard:** chat, providers, models, keys, proxy pools, usage and settings
  (SvelteKit).
- **Secure by default:** listens on loopback only, cookie sessions with CSRF
  protection, secrets sealed with AES-256-GCM, master key kept outside the database,
  encrypted database export.

## Quick start

Requirements:

- Rust (edition 2024, so Rust 1.94 or newer) and `cargo`
- Node.js 22.17 or newer, and `npm`
- `make`

```sh
git clone https://github.com/gilanggsb/routrix.git
cd routrix
(cd frontend/web && npm install)
make run
```

`make run` builds the dashboard, creates local state under `.routrix/`, and starts the
server on <http://127.0.0.1:20127>. Open `/dashboard` and sign in with the default
password `routrix-password`. Routrix makes you change it first: until you do, data
routes answer `403 password_change_required`.

## Usage

1. Open `/dashboard/providers` and add a provider with its base URL and credentials.
2. Open `/dashboard/keys` and create an API key (`sk-...`).
3. Call Routrix like you would call the upstream API:

```sh
curl http://127.0.0.1:20127/v1/chat/completions \
  -H "Authorization: Bearer sk-..." \
  -H "Content-Type: application/json" \
  -d '{"model": "<model-alias-or-combo>", "messages": [{"role": "user", "content": "Hi"}]}'
```

Send the key as `Authorization: Bearer` or `x-api-key`, not both. Every `/v1/*`
route also answers under `/api/v1/*`.

Useful `make` targets: `run`, `dev` (backend plus Vite on `:5173`), `provision`,
`reset-password` (restore the default password, keep data), `test`, `check`.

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

Build the static frontend and run the production Rust server on `127.0.0.1:20127`
(`make run` does the same and provisions local state under `.routrix/` first):

```sh
cd frontend/web && npm run build
cd ../..
cargo run --release -p server -- --auth-config .routrix/auth.json \
  --data-dir .routrix/data --key-file .routrix/master.key
```

`--auth-config` requires `--key-file`: the session key in `auth.json` is sealed with the
master key. Without `--auth-config` the server still starts, but warns that login and
every API route answer `503`.

Run validation and the production-server end-to-end test:

```sh
cargo fmt --check
cargo test --workspace --offline --locked
cargo test --workspace --features server/e2e-fixture --offline --locked
npm --prefix frontend/web run check
npm --prefix frontend/web run test:unit
npm --prefix frontend/web run build
npm --prefix frontend/web run test:e2e
npm --prefix frontend/web run test:e2e:production-auth
npm --prefix frontend/web run test:e2e:dashboard
```

## Deploying on a server

Defaults stay local-only: the server listens on `127.0.0.1:20127` and the dashboard
accepts logins only from `http://127.0.0.1:20127`. For a server, terminate TLS in a
reverse proxy (Caddy, nginx, …) and run routrix behind it.

Every response carries `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`,
`X-Frame-Options: DENY` and a same-origin `Content-Security-Policy` (with
`frame-ancestors 'none'`). The CSP allows inline scripts and styles because the
SvelteKit build embeds an inline bootstrap script. routrix does not set
`Strict-Transport-Security`; set HSTS at the TLS edge (proxy or tunnel).

1. Build the frontend and a release binary:

   ```sh
   npm --prefix frontend/web run build
   cargo build --release -p server --bin server --bin provision_test_auth
   ```

2. Copy `target/release/server` to the server, and copy `frontend/web/build/` next to
   it as `web/` (the binary finds `web/` beside itself), or point `--static-dir` at it.

3. Provision the auth config for the public HTTPS origin. Use your own password file;
   without one the documented default password is used and must be changed at first
   login.

   ```sh
   provision_test_auth /var/lib/routrix/auth.json /path/to/password.txt \
     --key-file /var/lib/routrix/master.key \
     --cli-token-file /var/lib/routrix/cli-token \
     --origin https://routrix.example.com
   ```

   `--origin` takes `https://host[:port]` (cookies become `Secure`, for use behind a
   TLS proxy) or a loopback `http://` origin; plain `http://` on a public host is
   refused. `make provision ORIGIN=https://routrix.example.com` passes the same flag.
   To move an existing install, provision a new auth config with the new origin and
   keep the existing `master.key` and data directory.

4. Start the server:

   ```sh
   server --auth-config /var/lib/routrix/auth.json \
     --data-dir /var/lib/routrix/data --key-file /var/lib/routrix/master.key \
     --bind 127.0.0.1:20127 --static-dir /opt/routrix/web
   ```

| Flag | Environment | Default | Purpose |
| --- | --- | --- | --- |
| `--bind IP:PORT` | `ROUTRIX_BIND` | `127.0.0.1:20127` | Listen address. Keep loopback when a proxy on the same host forwards to it; use `0.0.0.0:20127` or `[::]:20127` only when the proxy is elsewhere. |
| `--static-dir DIR` | `ROUTRIX_STATIC_DIR` | build dir of the checkout, else `web/` next to the binary | Dashboard assets. A directory given here must contain `index.html`. |
| `--trust-cf-connecting-ip` (no value) | `ROUTRIX_TRUST_CF_CONNECTING_IP=1` | off | Opt in to reading the client IP from the `CF-Connecting-IP` header for login lockout. Used only when the TCP peer is loopback (for example `cloudflared` on the same host); ignored for any other peer. Enable it only when the sole path to the listener is that local proxy. |

Flags win over environment variables. If the auth config, key file, database,
migration, static directory or listen address is unusable, the server prints
`routrix: startup failed: …` on stderr and exits with status 1 instead of serving
`503`s. A warning is printed when it listens on a non-loopback address with a
loopback-only origin.

Login lockout counts failures per TCP peer by default, so behind a reverse proxy
every client shares the proxy's address and one bucket. Behind `cloudflared` (or
another local tunnel that sets `CF-Connecting-IP`), start with
`--trust-cf-connecting-ip` to count per real client. The header is trusted only
when the flag is on and the peer is loopback; a missing or invalid header falls
back to the peer address. Do not enable it if the server is reachable from other
hosts without going through that proxy.

`GET /health` answers `200 ok` only when the auth config is loaded and, with
`--data-dir`, the database answers a query; otherwise it answers `503 unavailable`.

Inference routes (`/v1/chat/completions`, `/v1/messages`, `/v1/messages/count_tokens`,
`/v1/responses`, `/v1/responses/compact`, their `/api/v1/*` aliases and the dashboard
chat) accept JSON bodies up to 32 MiB, read only after the API key or session check;
larger bodies get `413`. Management routes keep the 64 KiB limit.

## Logging & Diagnostics

Routrix keeps the latest 500 structured log entries in an in-memory ring buffer (oldest
evicted at capacity) and mirrors sanitized error and warning lines to `stderr`. The
dashboard console log (`/dashboard/console-log`, backed by `GET /api/console-logs`,
`DELETE /api/console-logs`, and `GET /api/console-logs/stream`) stays behind dashboard
session authentication. If container `stdout`/`stderr` is unavailable, the in-memory
ring buffer and dashboard console log continue to work.

### Stable log fields

Each entry in `/api/console-logs` and `/api/console-logs/stream` uses a fixed JSON shape:

| Field | Type | Notes |
| --- | --- | --- |
| `seq` | integer | Monotonic sequence number (does not reset on clear). |
| `ts` | string | UTC timestamp (`YYYY-MM-DDTHH:MM:SSZ`). |
| `level` | string | `info`, `warn`, or `error`. |
| `source` | string | Subsystem label (for example `http`, `usage`, `gateway`, `server`). |
| `message` | string | Scrubbed summary line. HTTP 5xx entries use `route=<matched-route> status=<code> category=<category> duration=<duration>`; usage failures use `operation=<operation> [status=<code>] category=<category>`. |
| `operation` | string, optional | Fixed operation or matched-route label (max 64 chars). Omitted when unset. |
| `category` | string, optional | Fixed error category label (max 64 chars). Omitted when unset. |
| `request_id` | string \| `null` | Server-generated correlation ID (`req-...`). |
| `api_key_name` | string \| `null` | Display name of the calling API key for `/v1/*` and keyed dashboard chat requests (`null` when unkeyed). Control characters are stripped and values are capped at 64 characters. Key secrets, hashes, and key IDs are never logged. |
| `provider`, `provider_name` | string \| `null` | Upstream provider ID and display name when applicable. |
| `model`, `requested_model` | string \| `null` | Resolved model and client-requested model (scrubbed, capped at 200 characters). |
| `status` | integer \| `null` | HTTP status code when applicable. |
| `duration_ms` | integer \| `null` | Elapsed duration in milliseconds when applicable. |
| `detail` | string \| `null` | Scrubbed diagnostic detail kept in memory only (not printed to `stderr`; capped at 4096 characters globally, 256 characters for usage failures). |

Mirrored `stderr` lines follow a single-line format:

```text
[<level>] <source>[ request_id=<id>][ key=<api_key_name>]: <message>
```

HTTP 5xx logging records only the matched route template (or `unmatched`), status code,
fixed category (`internal_server_error`, `not_implemented`, `bad_gateway`,
`service_unavailable`, `gateway_timeout`, or `server_error`), and duration. Usage
handlers log fixed operation labels (`usage_stats`, `usage_history`, `usage_breakdown`,
`usage_request_details`, `usage_stream`, `usage_stream_snapshot`) with fixed error
categories; repeated identical SSE snapshot failures on the same stream are deduplicated
to at most one entry per operation and category every 30 seconds. Query strings, request
headers, cookies, credentials, prompts, request/response bodies, and raw SQL are never
logged.

### Request correlation (`x-request-id`) workflow

Every routed HTTP response carries a server-generated `x-request-id` header (`req-`
followed by 32 lowercase hex characters). Client-supplied `x-request-id` headers are
ignored and never echoed.

1. Capture the `x-request-id` response header from the failing client call or browser
   network panel.
2. Search for `request_id=<id>` in container logs or open `/dashboard/console-log` and
   filter by that request ID.
3. Open the entry's **Log detail** modal to inspect `api_key_name`, parsed operation and
   category, timeline of related entries, and copy the request ID.

Non-5xx responses still receive `x-request-id` without emitting an HTTP 5xx error entry.
Failures that happen after an SSE stream starts (such as `usage_stream_snapshot`) are
logged under the original stream's `request_id` without sending a second HTTP response.

### Console-log filters

`/dashboard/console-log` filters the in-memory entries client-side (all active filters
combine with logical AND):

- **Level:** `All`, `Info`, `Warn`, or `Error`.
- **API key:** dropdown built from `api_key_name` values currently in the buffer, plus
  `All` and `No key` (matches entries without a key name). If a selected key is evicted
  or cleared from the buffer, zero rows are shown and a removable `key: <name>` chip
  lets you reset the filter.
- **Search:** case-insensitive substring match across `message`, `source`,
  `api_key_name`, `provider`, `provider_name`, `model`, and `request_id`.
- **Request ID:** exact match on `request_id`, toggled from a log row or via **Filter
  this request** in the detail modal, with a removable `filter: <id>` chip.

### Inspecting Docker logs safely

Keep `docker logs` bounded by time and line count, and filter by `request_id`:

```sh
docker logs --since 15m --tail 200 --timestamps <container>
docker logs --since 15m --tail 200 <container> 2>&1 | grep -F 'request_id=<id>'
```

### Log rotation responsibility

Routrix does not write log files or rotate logs. It keeps at most 500 entries in memory
and writes mirrored error/warning lines directly to `stderr`. Operators own log
retention and rotation at the runtime or host layer (for example, Docker logging driver
`max-size` and `max-file` options, `journald`, or `logrotate`).

## API Key Limits & Quotas

Admins can configure per-API-key limits (`dailyTokenLimit`, `monthlyTokenLimit`, `lifetimeTokenLimit`, `rpmLimit`, `concurrentLimit`) from `/dashboard/keys` or `PUT /api/keys/{id}` .

- **Defaults:** a new key gets `rpmLimit` = 120 requests per minute and `concurrentLimit` = 10 when you do not set them (`POST /api/keys` also accepts both fields). The token quotas (`dailyTokenLimit`, `monthlyTokenLimit`, `lifetimeTokenLimit`) default to `null` / unlimited. Upgrading to schema v5 fills these two defaults once on existing keys where the limit is `null`. Values you set are never changed.
- **Unlimited on purpose:** set a limit to `null` (for example `PUT /api/keys/{id}` with `{"rpmLimit": null}`), or clear the field in the dashboard. A `null` limit stays unlimited.
- **Counters are process-local:** RPM and concurrency counters live in memory and reset when the server restarts.

- **Scope & excluded endpoints:** Limits apply to keyed inference requests across `/v1/chat/completions`, `/v1/messages`, `/v1/responses`, `/v1/responses/compact`, model aliases, and keyed `/api/dashboard/chat/completions`. Unkeyed admin dashboard chat preserves existing behavior. Non-inference/utility endpoints (`/`, `/v1`, `/v1/models*`, `/v1beta/models`, `/v1/messages/count_tokens`, `/v1/web/fetch`, and `/api/*` management routes) are excluded.
- **Rolling RPM & concurrency (single-process):** `rpmLimit` uses a rolling 60-second window and `concurrentLimit` holds a permit across upstream execution and downstream JSON/SSE body EOF or cancellation cleanup. The default `MemoryLimiter` runs in a single server process and resets runtime RPM/concurrency counters on restart.
- **Future shared backend contract:** The `Limiter` / `Lease` abstraction in `apps/server/src/features/keys/limiter/` is backend-independent and assumes any future shared backend (e.g., Redis) implements atomic admission, lease expiry/TTL for crashed workers, and explicit async `release()` without awaiting inside `Drop`.
- **UTC token quotas & soft-cap behavior:** Token quotas enforce committed reported `prompt + completion` tokens from SQLite (`apiKeyUsage`) using **UTC** calendar boundaries (`YYYY-MM-DD` daily, `YYYY-MM` monthly, `*` lifetime) and admission-time attribution. Quotas are **soft caps** checked before upstream dispatch: concurrent in-flight requests can overshoot, and missing or pruned `usageHistory` rows cannot substantiate historical lifetime totals. Usage persistence or quota-read failures surface explicit `503` errors (`usage_persistence_failed` / `quota_unavailable`) rather than silent bypass.

## Contributing

Issues and pull requests are welcome. Before you open a pull request, run the
validation commands from [Development](#development) and keep the change focused.
Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/).
For security problems, see [SECURITY.md](SECURITY.md) and do not open a public issue.

## License

Routrix is licensed under the [Apache License 2.0](LICENSE).
