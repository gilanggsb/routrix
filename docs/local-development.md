# Local development

This page covers running Routrix from a source checkout. For containers see
[Running with Docker](docker.md); for a server see [Deploying on a server](deployment.md).

## Requirements

- Rust 1.94 or newer (edition 2024) and `cargo`. CI pins 1.94.
- Node.js 22.17 or newer and `npm`. CI pins 22.17.
- `make` and a POSIX shell.

Install the frontend dependencies once:

```sh
cd frontend/web
npm ci
```

## Repository layout

| Path | What it holds |
| --- | --- |
| `apps/server/` | Rust crate `server`: the HTTP server (`src/main.rs`), the API (`src/features/*`) and two admin tools in `src/bin/` |
| `apps/server/src/bin/provision_test_auth.rs` | Creates `auth.json`, the master key and the CLI token |
| `apps/server/src/bin/reset_password.rs` | Sets a new random dashboard password, or the default with `--default` |
| `frontend/web/` | SvelteKit dashboard, built as static files into `frontend/web/build/` |
| `Dockerfile` | Multi-stage image: dashboard build, Rust build, distroless runtime |
| `.github/workflows/` | CI (`ci.yml`) and tag releases (`release.yml`) |
| `.grimoire/` | Internal planning notes and decision records |

## First run

```sh
make run
```

This runs three steps:

1. `build-web`: `npm --prefix frontend/web run build`, which also writes
   `build/csp-hashes.json` (the hashes the Content-Security-Policy needs).
2. `provision`: creates the state directory on the first run (see below). Later runs
   print "already provisioned" and change nothing.
3. Starts `cargo run -p server` with `--auth-config`, `--data-dir` and `--key-file`
   pointing into `.routrix/`, listening on `127.0.0.1:20127`.

Then open <http://127.0.0.1:20127/dashboard>, sign in with `routrix-password` and
set your own password. See [Auth flow](auth-flow.md).

## Hot reload

```sh
make dev
```

`make dev` builds the server binary, provisions if needed, starts the backend on
`127.0.0.1:20127` and the Vite dev server on port `5173`. Open
<http://127.0.0.1:5173/dashboard>. Vite proxies `/api`, `/v1`, `/v1beta` and `/health`
to `:20127` and rewrites the `Origin` header to the backend origin, so logins work
through the proxy. Vite listens on all interfaces (`host: true`), so other devices on
your network can open the dev dashboard too. Stopping `make dev` (Ctrl+C) also stops the backend.

To run the two halves in separate terminals, use `make dev-backend` and
`make dev-frontend`.

### Ports and a second checkout

`make dev` uses the first free port from `20127` for the backend and from `5173` for Vite,
and prints the URLs it picked. A second checkout (for example a git worktree) running
`make dev` at the same time gets `20128` and `5174`. The backend starts with
`ROUTRIX_ORIGIN` set to its own port, so the origin stored in that checkout's
`.routrix/auth.json` follows the port on every start.

To force ports, pass them; `make dev` stops with a message when one is busy:

```sh
make dev DEV_BACKEND_PORT=20200 DEV_WEB_PORT=5200
```

Sign-in cookies are kept per host, not per port. With two dashboards open on
`127.0.0.1`, signing in to one can sign you out of the other. Open one on `127.0.0.1`
and the other on `localhost`. `make dev-backend` and `make dev-frontend` keep the
fixed ports `20127` and `5173`.

## State directory

`make provision` (run by `make run`, `make dev` and `make dev-backend`) creates
`.routrix/`, which git ignores:

| File | Purpose |
| --- | --- |
| `.routrix/auth.json` | Dashboard password hash (Argon2id), CLI token verifier, dashboard origin, session lifetime and the session signing key, sealed with the master key. Mode `0600`. |
| `.routrix/master.key` | 32-byte master key. Unseals the session key and every provider secret in the database. Mode `0600`. |
| `.routrix/cli-token` | Random 64-character token for re-authenticating sensitive operations from scripts. Mode `0600`. |
| `.routrix/data/db/data.sqlite` | SQLite database: providers, keys, combos, aliases, usage. |
| `.routrix/data/backups/` | Copies of legacy JSON data files, taken when Routrix imports them into the database. |

Keep `master.key` with the database: without it the stored provider secrets cannot be
read. Routrix refuses to start if `auth.json` or `master.key` has the wrong
permissions.

`make provision` writes `routrix-password` to a temporary password file, provisions
with it and deletes the file, so the first login always uses the default password and
must change it. To provision with your own password instead, put it in
`.routrix/password.txt` (no trailing newline, mode `0600`) before the first run; that
file is used and kept.

The Makefile variables can move or reshape the state. Set them in `.env` at the
repository root (one `KEY=value` per line, no quotes; see `.env.example`) or on the
command line, which wins over `.env`:

| Variable | Default | Meaning |
| --- | --- | --- |
| `STATE_DIR` | `.routrix` | Base directory |
| `AUTH_CONFIG` | `$(STATE_DIR)/auth.json` | Auth config path |
| `KEY_FILE` | `$(STATE_DIR)/master.key` | Master key path |
| `DATA_DIR` | `$(STATE_DIR)/data` | Database directory |
| `CLI_TOKEN_FILE` | `$(STATE_DIR)/cli-token` | CLI token path |
| `PASSWORD_FILE` | `$(STATE_DIR)/password.txt` | Optional initial password |
| `ORIGIN` | `http://127.0.0.1:20127` | Dashboard origin baked into `auth.json` |

Example: `make run STATE_DIR=/tmp/routrix-test` keeps a second, separate install.

If provisioning stopped halfway (for example `auth.json` exists but `master.key` does
not), `make provision` refuses to continue. Run `make clean-local` to delete
`.routrix/` and start over. That deletes all local data.

## Resetting the password

```sh
make reset-password
```

This rewrites the password in `auth.json` to `routrix-password` (the target passes
`--default`; without it `reset_password` prints a random password) and keeps everything
else. Restart the server afterwards; the next login has to change the password again.

## Tests

Install the Playwright browser once for the end-to-end suites:

```sh
cd frontend/web
npx playwright install chromium
```

| Command | What it runs |
| --- | --- |
| `make check` | `cargo fmt --check`, `cargo check --workspace --offline --locked`, `npm run check` (svelte-check) |
| `make test-rust` | `cargo fmt --check`, then `cargo test --workspace` with and without the `server/e2e-fixture` feature |
| `make test-unit` | svelte-check and the Node unit tests (`npm run test:unit`) |
| `make test-e2e-fixture` | The `test:e2e` Playwright suite (fixture server) |
| `make test-e2e-production` | The `test:e2e:production-auth` and `test:e2e:dashboard` Playwright suites (real server with a provisioned auth config) |
| `make test-e2e` | Both of the above, one after the other. Do not run them side by side: they share a port and `target/release/server` |
| `make test` | All of the above |

The Rust commands use `--offline --locked`, so fetch crates once first (any
`cargo build` does). The Playwright suites start their own server on port 20127, so
stop `make run` or `make dev` before running them.

CI (`.github/workflows/ci.yml`) runs on pushes to `main` and `development` and on pull
requests. [CI and releases](ci.md) lists every job and when it runs. The main ones:

- `rust`: `cargo fmt --check` and both `cargo test` variants, one job per variant.
- `supply-chain`: `cargo deny check` and `npm audit --omit=dev --audit-level=high`.
- `frontend`: `npm ci`, `check`, `test:unit` and `build`.
- `e2e`: prebuilds the server, then runs the Playwright suites, in one job for `fixture` and one for `production`.

Pushing a `v*` tag runs `release.yml`, which reruns CI and attaches a
`routrix-<tag>-linux-x86_64.tar.gz` (server binary plus `web/`) to a GitHub release.
