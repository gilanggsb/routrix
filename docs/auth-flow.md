# Auth flow

Routrix has two separate ways in:

- **The dashboard and the management API (`/api/*`)** use a password, a session
  cookie and a CSRF token. There is one dashboard user.
- **The gateway (`/v1/*` and `/api/v1/*`)** uses API keys (`sk-...`) that you create
  in the dashboard. See [Request flow](request-flow.md).

## 1. Provisioning

`provision_test_auth` (run by `make provision`, `make docker-provision` or by hand,
see [Deploying on a server](deployment.md#3-provision)) creates three files:

| File | Holds |
| --- | --- |
| `auth.json` | The dashboard password as an Argon2id hash (19 MiB, 2 passes), a PBKDF2 verifier for the CLI token, the dashboard origin and cookie mode, the session lifetime, and the session signing key sealed with the master key. Binary format, mode `0600`. |
| `master.key` | 32 random bytes. Unseals the session key in `auth.json` and every provider secret stored in the database. |
| `cli-token` | 64 hex characters, random per install. |

The origin decides the cookie mode:

- `https://…` origins get `Secure` cookies named `__Host-routrix_session` and
  `__Host-routrix_refresh`, for a server behind a TLS proxy.
- `http://` loopback origins (local use) get non-`Secure` cookies named
  `routrix_session` and `routrix_refresh`, because browsers do not send `Secure`
  cookies over plain HTTP.

If `ROUTRIX_ORIGIN` is set, the server checks it on every start. When it differs from
the stored origin, the server rewrites `auth.json` with the new origin and cookie mode
before it listens. The variable always wins over `auth.json`.

At startup the server loads `master.key`, opens `auth.json` with it, then opens and
migrates the database. If any step fails it exits with `routrix: startup failed: …`.

## 2. Login

```mermaid
sequenceDiagram
    participant B as Browser
    participant R as Routrix
    B->>R: POST /api/auth/login {"password": "..."}
    Note over R: Origin must equal the configured origin<br/>Sec-Fetch-Site must be same-origin<br/>client not locked out
    R->>R: verify the password (Argon2id)
    R-->>B: 200, session cookie + refresh cookie
    B->>R: GET /api/auth/csrf (session cookie)
    R-->>B: {"csrfToken": "..."}
    B->>R: POST/PUT/PATCH/DELETE /api/... with X-CSRF-Token
```

- The body must be exactly `{"password": "..."}`.
- The `Origin` header must equal the origin in `auth.json`, and `Sec-Fetch-Site` must
  be `same-origin`. Browsers set both. Anything else (another port, another host name,
  a script without these headers) gets `401`.
- **Lockout:** 5 failed attempts within 60 seconds lock that client out for 120
  seconds (`429`). The client is the TCP peer address, or `CF-Connecting-IP` when
  `--trust-cf-connecting-ip` is on and the peer is loopback.
- An older install whose password is still a PBKDF2 hash is re-hashed with Argon2id on
  the first successful login.

## 3. Forced password change

At startup Routrix checks whether the stored password is the default
`routrix-password`. If so, every authenticated data route answers
`403 {"error": "password_change_required"}` until the password is changed; only the
session, CSRF, logout and password-change routes work. The dashboard shows the change
form instead of its pages. `GET /api/settings/require-login` reports
`"defaultPassword": true` while this is the case.

`POST /api/auth/password` with `{"currentPassword": "...", "newPassword": "..."}`
(and the CSRF header) changes it. The new password must be 8 to 4096 bytes, must not
be `routrix-password` or `routrix-local-dev-password`, and must differ from the current
one. Failed attempts count toward the login lockout. On success Routrix rewrites
`auth.json`, signs out every session and returns a fresh session for the caller.

A password set at provisioning that is not the default is never forced to change.

## 4. Sessions

- The session cookie lives for the session lifetime set at provisioning (900 seconds
  with `make provision` and `make docker-provision`; 60 seconds minimum, 30 days
  maximum).
- The refresh cookie lives for the session lifetime or 7 days, whichever is longer,
  capped at 30 days. `POST /api/auth/refresh` (same origin checks as login) swaps it for
  a new session and refresh pair. Reusing an old refresh token signs out the whole
  chain of sessions that came from that login.
- `GET /api/auth/session` tells whether the session is valid.
- `POST /api/auth/logout` (with the CSRF header) ends the session and its refresh
  chain.
- Sessions are kept in memory. **Restarting the server signs everyone out.**

Every state-changing `/api/*` request needs the session cookie, the `Origin` and
`Sec-Fetch-Site` checks above and an `X-CSRF-Token` header from `GET /api/auth/csrf`.
The CSRF token is bound to the session.

## 5. Re-authentication for sensitive operations

Some operations need exactly one of these headers on top of the session:

- `X-Routrix-Reauth-Password`: the dashboard password, or
- `X-Routrix-CLI-Token`: the content of the `cli-token` file.

Sending both, or the old shared token that early versions wrote into every install,
gets `401`. So does a wrong value. The CLI token is for scripts.

**Database export and import** (`GET` and `POST /api/settings/database`) always need
it; sending neither header gets `401`. The dashboard asks for the password in the
export and import dialogs. Backups are also encrypted with a passphrase of at least 12
characters, sent in its own header.

**Moving a stored provider secret to another origin** (scheme, host and port) needs it
too. Without either header the answer is `403 {"error": "reauth_required"}`, nothing is
saved, and the client repeats the request with the header. This covers:

- `PUT /api/providers/{id}` that keeps any stored secret and changes where it goes
  (`baseUrl`, `url`, `provider`, `nodeId`, …);
- `POST`, `PUT` and `DELETE` on `/api/provider-nodes` that change where the secret of
  any connection goes, inactive connections included.

A new path on the same origin needs nothing. Neither does a change that leaves the
connection with no URL at all, or a save that replaces every stored secret with a new
one.

## 6. Resetting a forgotten password

There is no reset over HTTP. With access to the files:

```sh
make reset-password          # local .routrix/
make docker-reset-password   # Docker volume
reset_password /path/to/auth.json   # anywhere else
```

The tool rewrites the password in `auth.json` and keeps the origin, keys and data.
By default it picks a random password, prints it once and marks it as one that has to
be changed. `make reset-password` passes `--default`, which sets `routrix-password`
instead. Restart the server (the Docker target does this for you); either way the next
login goes through the forced password change again.

## 7. Gateway API keys

API keys are separate from the dashboard login:

- Create, edit and disable them in **API Keys** (`/dashboard/keys`) or with
  `/api/keys`.
- Clients send them as `Authorization: Bearer sk-...` or `x-api-key: sk-...`. Sending
  both, or two of either, is rejected with `401`.
- An unknown or disabled key gets `401`; a model outside the key's allow-list gets
  `403 model access denied`.
- Limits and quotas are described in [API key limits and quotas](api-keys.md).

The dashboard's own **Local Chat** uses the session instead of a key. It can
optionally act as one of your keys, so that key's allow-list and limits apply.
