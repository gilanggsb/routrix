<p>
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/brand/routrix-horizontal-dark.svg" />
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/brand/routrix-horizontal-light.svg" />
    <img alt="Routrix" src="docs/assets/brand/routrix-horizontal-light.svg" height="56" />
  </picture>
</p>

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
  provider nodes, optionally reached through a proxy pool.
- **Model aliases and combos:** map a model name to another model, or to a combo of
  several models that Routrix tries in order until one answers.
- **API keys with limits:** per-key model allow-list, daily, monthly and lifetime
  token quotas, requests per minute and concurrency. See
  [API key limits and quotas](docs/api-keys.md).
- **Usage tracking:** stats, history, breakdowns, request details and a live request
  stream, plus a live console log.
- **Probe Model:** verify the actual model behind a provider, gateway model/combo,
  or custom endpoint using local Dubias scoring without sending API keys to third
  parties. See [Probe Model](docs/probe-model.md).
- **Dashboard:** chat, providers, API keys, combos and aliases, proxy pools, usage,
  live monitoring, console log and settings (SvelteKit).
- **Secure by default:** listens on loopback only, cookie sessions with CSRF and
  origin checks, Argon2id password hashing, provider secrets sealed with AES-256-GCM
  under a master key kept outside the database, and encrypted database backups.

## Quick start

There are three ways to run Routrix. Each serves the dashboard and the API on
<http://127.0.0.1:20127> unless you choose another address.

### On a server (prebuilt image)

Requirements: Docker with the Compose plugin, `make`, and a Linux x86_64 host.

Each [release](https://github.com/gilanggsb/routrix/releases) ships
`routrix-deploy-<tag>.tar.gz`, a small bundle that pulls the image
`ghcr.io/gilanggsb/routrix` instead of building it:

```sh
VERSION=v0.1.0
curl -fsSLO https://github.com/gilanggsb/routrix/releases/download/$VERSION/routrix-deploy-$VERSION.tar.gz
tar -xzf routrix-deploy-$VERSION.tar.gz && cd routrix
./setup.sh      # local only, Caddy with automatic HTTPS, or your own proxy
make up
make password   # prints the first password; you choose a new one at first login
```

See [Running with Docker](docs/docker.md#install-from-a-release) for the questions
`setup.sh` asks, updates, backups and the other `make` targets.

### With Docker (build from source)

Requirements: Docker and `make`.

```sh
git clone https://github.com/gilanggsb/routrix.git
cd routrix
mkdir -p routrix-data && sudo chown 65532:65532 routrix-data
make docker-run
```

The first `make docker-run` asks for the host address, port, dashboard origin, data
folder and Docker network (Enter keeps each default) and saves the answers to `.env`.
It then builds the image, provisions the auth config and master key in the data folder
(first run only), and starts the container `routrix` in the background. Follow the logs with `make docker-logs` and stop it with
`make docker-stop`. See [Running with Docker](docs/docker.md) for ports, origins and
the other targets.

### From source

Requirements:

- Rust 1.94 or newer (edition 2024) and `cargo`
- Node.js 22.17 or newer and `npm`
- `make`

```sh
git clone https://github.com/gilanggsb/routrix.git
cd routrix
(cd frontend/web && npm ci)
make run
```

`make run` builds the dashboard, provisions local state under `.routrix/` (first run
only) and starts the server. See [Local development](docs/local-development.md) for
hot reload, the state directory and tests.

### First login

Open <http://127.0.0.1:20127/dashboard> and sign in with the default password `routrix-password`. Live gateway telemetry is available at `/dashboard/live-monitoring`. Routrix makes you change it first: until you do, every data route
answers `403 password_change_required`. Forgot the password? `make reset-password`
sets it back to the default and keeps your data; `make docker-reset-password` prints a
new random password instead.

## Usage

1. Open **Providers** (`/dashboard/providers`) and add a provider with its base URL
   and credentials.
2. Optionally open **Combos & Model Alias** (`/dashboard/models`) to add aliases or
   combos.
3. Open **API Keys** (`/dashboard/keys`) and create a key (`sk-...`).
4. Call Routrix like you would call the upstream API:

```sh
curl http://127.0.0.1:20127/v1/chat/completions \
  -H "Authorization: Bearer sk-..." \
  -H "Content-Type: application/json" \
  -d '{"model": "<model, alias or combo>", "messages": [{"role": "user", "content": "Hi"}]}'
```

Send the key as `Authorization: Bearer` or `x-api-key`, not both. Every `/v1/*` route
also answers under `/api/v1/*`. To pin a provider, write the model as
`<provider-or-prefix>/<model>`. [Request flow](docs/request-flow.md) explains how a
request is routed, limited and failed over.

### Live monitoring persistence

Live gateway telemetry at `/dashboard/live-monitoring` can optionally persist a
bounded metadata-only checkpoint in SQLite (`kv` row `monitoring` / `checkpoint.v1`),
configured under **Settings → Monitoring history retention**:

- **Defaults:** disk flush interval **5 minutes** (`monitoringFlushIntervalMinutes`),
  recent history TTL **24 hours** (`monitoringRecentRetentionHours`). Allowed
  intervals are `{0, 1, 5, 15, 30, 60}` minutes (`0` = Off) and TTL values are
  `{1, 6, 12, 24, 72, 168}` hours.
- **Stored data:** metadata only (model and provider names, API key labels,
  recognized client names, time to first token,
  output token count and rate, request and response sizes, chunk count, estimated
  context size, allowlisted stage timings, error status and reason,
  concurrency bucket peaks with downtime gap markers, and health history samples).
  Prompts, tool payloads, raw API keys, headers, and
  active in-flight requests are never written to the checkpoint.
- **Logical caps vs file size:** recent history holds up to **100** completed
  requests and the checkpoint value is capped at **1 MiB** (`1,048,576` UTF-8
  bytes). This is a logical value cap, not the physical SQLite database or WAL
  file size. The monitoring checkpoint is excluded from database backups/exports.
- **Crash & expiry behavior:** updates between flushes may be lost on crash, and
  samples shorter than the flush interval may expire before recovery. Expired
  recent requests are pruned by TTL even when disk persistence is **Off**.
- **Off and Clear:** switching to **Off** or clicking **Clear history** removes the
  `checkpoint.v1` row (and **Clear** resets in-memory recent history) without
  deleting billing usage or interrupting active requests. It is **not** a secure
  erase of SQLite WAL pages or prior backups.
- **Status & troubleshooting:** `GET /api/monitoring/history` reports `off`,
  `empty`, `saved`, `error`, or `unavailable` (when the DB is absent). Invalid
  legacy settings disable persistence without deleting data until fixed; foreign
  or oversized checkpoint revisions are preserved with warnings; shutdown waits
  at most a bounded window if SQLite is write-locked.

## Make targets

Run `make` or `make help` for the full list.

| Target | What it does |
| --- | --- |
| `make run` | Build the dashboard, provision `.routrix/` and run the server |
| `make dev` | Backend on `:20127` plus Vite hot reload on `:5173` (next free ports when busy, see [Local development](docs/local-development.md#ports-and-a-second-checkout)) |
| `make provision` | Create `.routrix/auth.json`, `master.key` and `cli-token` |
| `make reset-password` | Set the dashboard password back to the default, keep data |
| `make check` | `cargo fmt --check`, `cargo check` and the Svelte typecheck |
| `make test` | Rust tests, frontend unit tests and the Playwright suites |
| `make clean-local` | Delete `.routrix/` (all local data) |
| `make docker-setup` | Ask for the Docker settings again and save them to `.env` |
| `make docker-config` | Show the Docker settings in effect |
| `make docker-build` | Build the Docker image `routrix:local` |
| `make docker-provision` | Provision the data folder (`./routrix-data` by default) |
| `make docker-run` | Build, provision and (re)start the `routrix` container |
| `make docker-logs` | Follow the container logs |
| `make docker-stop` | Stop and remove the container, keep the data |
| `make docker-reset-password` | Set a new random password in the data folder, print it and restart |
| `make docker-clean` | Remove the container; a named volume is deleted, a host folder kept |

Settings for both local and Docker targets can live in `.env` (see `.env.example`).

## Documentation

- [Local development](docs/local-development.md): setup, `make` targets, state
  directory, tests.
- [Running with Docker](docs/docker.md): image, volume, ports and origin.
- [Deploying on a server](docs/deployment.md): release binary, TLS reverse proxy,
  server flags, health check.
- [Updates from Settings](docs/updates.md): how Check for updates, Update now and the
  rollback work, with diagrams.
- [CI and releases](docs/ci.md): what each workflow job checks, with diagrams of
  the flow from a branch to a release.
- [Releasing](docs/releasing.md): how a merge into `main` becomes a versioned
  release and image.
- [Auth flow](docs/auth-flow.md): provisioning, login, forced password change,
  sessions, CSRF, re-authentication and password reset.
- [Request flow](docs/request-flow.md): what happens to a `/v1/*` request.
- [API key limits and quotas](docs/api-keys.md)
- [Usage API](docs/usage-api.md): periods, history and breakdown queries.
- [Pricing resolution & catalog sync](docs/pricing-sync.md): 6-step cost fallback,
  `models.dev` ETag sync flow, Settings controls and zero-cost backfill.
- [Performance and RAM](docs/performance.md): load test results (p50/p90/p99, peak RAM), RAM sizing,
  measured peaks, settings that change RAM, how to measure, high-RAM troubleshooting.
- [Logging and diagnostics](docs/logging.md): log fields, `x-request-id`
  correlation, console-log filters, Docker logs.
- [DESIGN.md](DESIGN.md): dashboard visual design notes.
- [SECURITY.md](SECURITY.md): how to report a vulnerability.

## Contributing

Issues and pull requests are welcome. Before you open a pull request, run
`make check` and `make test` (see [Local development](docs/local-development.md#tests))
and keep the change focused. Commit messages follow
[Conventional Commits](https://www.conventionalcommits.org/). For security problems,
see [SECURITY.md](SECURITY.md) and do not open a public issue.

## License

Routrix is licensed under the [Apache License 2.0](LICENSE).
