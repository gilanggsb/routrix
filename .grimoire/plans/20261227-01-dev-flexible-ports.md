# Plan: flexible ports for `make dev`

- Status: in-progress
- Date: 2026-12-27
- Branch: chore/dev-flexible-ports (from development)
- Size: Small (3-4 files, about 80 lines)

## Goal

Two checkouts (main repo and a worktree) can run `make dev` at the same time without a port
clash, and login works in both.

## Facts (from the audit)

- Vite port 5173 is fixed with `strictPort` (`frontend/web/vite.config.ts:79-80`).
- The Vite proxy target and the Origin rewrite use a fixed `http://127.0.0.1:20127` (`vite.config.ts:7`, `:48-62`).
- The dev Origin check only accepts port 5173 (`vite.config.ts:8`, `:26-34`).
- `make dev` starts the backend without `--bind` (`Makefile:81-90`). The server takes `ROUTRIX_BIND` and
  `ROUTRIX_ORIGIN`; `ROUTRIX_ORIGIN` rewrites the origin in `.routrix/auth.json` on each start (per checkout).
- Cookies are scoped by host, not port: two dashboards on `127.0.0.1` share the session cookie.

## Tasks

### [x] P1. Ports from variables, with automatic free-port pick

- CODER: native
- Files: `Makefile`, `frontend/web/vite.config.ts`, `scripts/dev-free-port.sh` (new, about 15 lines)
- Interface:
  - `make dev` picks the first free port from 20127 upward for the backend and from 5173 upward
    for Vite. `make dev DEV_BACKEND_PORT=20200 DEV_WEB_PORT=5200` forces ports (error if busy).
  - The backend gets `--bind 127.0.0.1:<backend>` and `ROUTRIX_ORIGIN=http://127.0.0.1:<backend>`.
  - Vite reads `ROUTRIX_DEV_BACKEND_PORT` and `ROUTRIX_DEV_WEB_PORT` (defaults 20127 and 5173) for
    its port, proxy target, Origin rewrite and allowed dev origins.
  - The start message prints the real URLs.
- Test: run `make dev` twice (main repo and a worktree): both start; the second gets 20128 and 5174;
  login works in both (in two different hosts, see edge cases); `npm run check` passes; Playwright
  e2e still uses its own `ROUTRIX_E2E_PORT` and is not changed.
- Edge cases: a port taken between the pick and the bind (the start fails with a clear message, run
  again); `lsof` missing (fall back to the default port); the shared cookie on one host (use
  `127.0.0.1` for one and `localhost` for the other; documented, not fixed).

### [ ] P2. Docs

- CODER: native
- Files: `docs/local-development.md`, `README.md` (dev ports lines only)
- Interface: how ports are picked, how to force them, the shared-cookie note.

## Verify

`make check`, `make test-unit`, two `make dev` runs side by side, login in both.
