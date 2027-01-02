# Deploying on a server

Routrix speaks plain HTTP and is meant to sit behind a TLS reverse proxy (Caddy,
nginx, a Cloudflare tunnel, …) when anything other than the local machine uses it. By
default it listens on `127.0.0.1:20127` and accepts dashboard logins only from
`http://127.0.0.1:20127`.

You can deploy it in two ways:

- **Docker:** the release bundle pulls the prebuilt image and can run Caddy for
  HTTPS; see [Install from a release](docker.md#install-from-a-release). To build the
  image yourself, see [Build from source](docker.md#build-from-source).
- **Binary:** the rest of this page.

## 1. Build

```sh
npm --prefix frontend/web ci
npm --prefix frontend/web run build
cargo build --release --locked -p server \
  --bin server --bin provision_test_auth --bin reset_password
```

This gives `target/release/server`, the two admin tools next to it, and the dashboard
in `frontend/web/build/`.

Tagged releases on GitHub also ship `routrix-<tag>-linux-x86_64.tar.gz` with `server`,
`provision_test_auth`, `reset_password` and `web/`, plus a `.sha256` file to check the
download with `sha256sum -c`.

## 2. Install

Copy `server` (and the admin tools) to the server, and copy `frontend/web/build/` next
to the binary as `web/`. The server looks for `web/` beside itself, or use
`--static-dir`. For example:

```
/opt/routrix/server
/opt/routrix/provision_test_auth
/opt/routrix/reset_password
/opt/routrix/web/index.html …
```

Create a state directory owned by the user that runs Routrix, with mode `0700`, for
example `/var/lib/routrix`.

## 3. Provision

Write the initial password to a private file, then provision for the public HTTPS
origin:

```sh
umask 077
printf '%s' 'your-long-password' > /var/lib/routrix/password.txt
/opt/routrix/provision_test_auth /var/lib/routrix/auth.json /var/lib/routrix/password.txt \
  --key-file /var/lib/routrix/master.key \
  --cli-token-file /var/lib/routrix/cli-token \
  --origin https://routrix.example.com
rm /var/lib/routrix/password.txt
```

Always pass a password file. Without one, the tool uses a fixed built-in password that
is not the documented default, so the dashboard does not force you to change it. If
you want the forced change at first login, put `routrix-password` in the file.

| Option | Meaning |
| --- | --- |
| first argument | Path of the new `auth.json`. Must not exist yet. |
| second argument | File with the dashboard password, read as is (a trailing newline is part of the password). Up to 4096 bytes; use at least 8, the minimum the dashboard enforces when you change it. `/dev/stdin` works. |
| `--key-file PATH` | Create a new 32-byte master key and seal the session key with it. Must not exist yet. |
| `--cli-token-file PATH` | Write a random CLI token here. Without it the token is generated and thrown away. |
| `--origin ORIGIN` | Dashboard origin. Default `http://127.0.0.1:20127`. |
| `--session-lifetime SECS` | Session cookie lifetime in seconds. Default and minimum 60. `make provision` uses 900. |

`--origin` takes `https://host[:port]`, which gives `Secure`, `__Host-` cookies for use
behind a TLS proxy, or an `http://` origin on a loopback host (`127.0.0.1`, `::1`,
`localhost`). Plain `http://` on any other host is refused. The origin must be exactly
what the browser shows: scheme, host and port, no path.

`make provision ORIGIN=https://routrix.example.com` runs the same tool for a checkout's
`.routrix/` directory.

## 4. Start

```sh
/opt/routrix/server \
  --auth-config /var/lib/routrix/auth.json \
  --data-dir /var/lib/routrix/data \
  --key-file /var/lib/routrix/master.key \
  --bind 127.0.0.1:20127 \
  --static-dir /opt/routrix/web
```

`--auth-config`, `--data-dir` and `--key-file` go together: the master key unseals the
session key in `auth.json`, and the server refuses to start with only some of them.
Started with none of them, it runs but warns that login and every API route answer
`503`.

### Server options

| Flag | Environment | Default | Purpose |
| --- | --- | --- | --- |
| `--auth-config PATH` | | none | Auth config from step 3. |
| `--data-dir DIR` | | none | Database directory. Created if missing; the database lives in `DIR/db/data.sqlite`. |
| `--key-file PATH` | | none | Master key from step 3. |
| `--bind IP:PORT` | `ROUTRIX_BIND` | `127.0.0.1:20127` | Listen address. Keep loopback when the proxy runs on the same host; use `0.0.0.0:20127` or `[::]:20127` only when it runs elsewhere. |
| `--static-dir DIR` | `ROUTRIX_STATIC_DIR` | the checkout's `frontend/web/build/` if it exists, else `web/` next to the binary | Dashboard assets. A directory given here must contain `index.html`. |
| `--trust-cf-connecting-ip` (no value) | `ROUTRIX_TRUST_CF_CONNECTING_IP=1` | off | Read the client IP for login lockout from `CF-Connecting-IP`. See [Login lockout behind a proxy](#login-lockout-behind-a-proxy). |
| `--trusted-proxy LIST` | `ROUTRIX_TRUSTED_PROXY` | none | Addresses or CIDR ranges of reverse proxies, separated by commas or spaces, whose `X-Forwarded-For` header names the client for login lockout. See [Login lockout behind a proxy](#login-lockout-behind-a-proxy). |
| | `ROUTRIX_ORIGIN` | none | Dashboard origin. Used for [first-run setup](#first-run-setup) and applied to `auth.json` on every start; it always wins over the stored origin. |
| | `ROUTRIX_INITIAL_PASSWORD_FILE` | none | File with the first dashboard password for [first-run setup](#first-run-setup). Without it a random password is printed. |
| | `ROUTRIX_STREAM_HANDSHAKE_TIMEOUT_SECS` | `60` | Seconds to wait for a provider's response headers before the next candidate is tried. |
| | `ROUTRIX_STREAM_IDLE_TIMEOUT_SECS` | `120` | Longest silence from a provider during a response. |
| | `ROUTRIX_STREAM_MAX_EVENT_BYTES` | `16777216` (16 MiB) | Largest single server-sent event from a provider. |
| | `ROUTRIX_STREAM_MAX_TOTAL_BYTES` | unlimited | Total size of a response streamed to the client. Non-streaming requests keep their built-in limits. |
| | `MALLOC_ARENA_MAX` | glibc default (8 per core) | Read by glibc, not by Routrix. `2` is recommended on Linux; see [Memory](#memory). |
| | `MALLOC_MMAP_THRESHOLD_` | glibc default (dynamic) | Read by glibc, not by Routrix. `1048576` is recommended on Linux; see [Memory](#memory). |

The four `ROUTRIX_STREAM_*` values are whole numbers above zero; an empty value means
the default.

Flags win over environment variables. If the auth config, key file, database,
migration, static directory, listen address or a `ROUTRIX_STREAM_*` value is unusable, the server prints
`routrix: startup failed: …` on stderr and exits with status 1. It prints a warning,
and keeps running, when the dashboard assets are missing or when it listens on a
non-loopback address with a loopback-only origin.

`auth.json` and `master.key` must be regular files with mode `0600` and no symlinks in
their path.

When `ROUTRIX_ORIGIN` is set and differs from the origin stored in `auth.json`, the
server updates `auth.json` to the new origin; see
[Moving to another origin](#moving-to-another-origin).

### First-run setup

Instead of step 3, the server can provision itself. When `--auth-config` and
`--key-file` are given and neither file exists, it creates `auth.json`, `master.key`
and `cli-token` (next to `auth.json`) before it starts, using `ROUTRIX_ORIGIN` as the
dashboard origin. The first password comes from `ROUTRIX_INITIAL_PASSWORD_FILE` (one
trailing newline is ignored, at least 8 bytes). Without that file the server generates
a random password and prints it once on stdout, never in the dashboard's console log;
that password has to be changed at the first login.

If only one of the two files exists, the server refuses to start rather than overwrite
it. Without `ROUTRIX_ORIGIN` it refuses to start too, and names the variable.

`server --health-check [--bind IP:PORT]` asks `GET /health` on the listen address
(`ROUTRIX_BIND` or `127.0.0.1:20127`; `0.0.0.0` and `[::]` are checked on loopback) and
exits with status 0 only on `200`. It needs no shell or `curl`, so it works as a
container health check.

## 5. Reverse proxy

The proxy terminates TLS and forwards to the listen address. A minimal Caddyfile:

```
routrix.example.com {
    reverse_proxy 127.0.0.1:20127
}
```

For nginx, also:

- allow large bodies: inference routes take up to 128 MiB (`client_max_body_size 128m;`),
- turn off buffering for streamed responses (`proxy_buffering off;`), since chat
  completions and the live usage and console log pages use server-sent events,
- forward the browser's `Origin` header unchanged (nginx does by default).

Routrix does not set `Strict-Transport-Security`; set HSTS at the TLS edge.

A complete nginx server block:

```nginx
server {
    listen 443 ssl;
    server_name routrix.example.com;
    # ssl_certificate and ssl_certificate_key here

    client_max_body_size 128m;

    location / {
        proxy_pass http://127.0.0.1:20127;
        proxy_http_version 1.1;
        proxy_buffering off;
        proxy_read_timeout 1h;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto $scheme;
    }
}
```

Then start the server with `--trusted-proxy 127.0.0.1` so the login lockout counts each
client (see below). With the Docker release bundle and nginx on the host, use
`ROUTRIX_TRUSTED_PROXY=172.31.240.1` instead, because the container sees the host as the
gateway of its `routrix` network.

### Firewall

Open only what the proxy needs: ports 80 and 443 (80 is used for certificate
challenges and the redirect to HTTPS), plus SSH. With `ufw`:

```sh
sudo ufw allow OpenSSH
sudo ufw allow 80,443/tcp
sudo ufw enable
```

Keep the Routrix port (`20127`) closed and listening on `127.0.0.1`. If the proxy runs
on another machine and the port has to listen on a public address, allow it only from
that machine, for example `sudo ufw allow from 10.0.0.5 to any port 20127 proto tcp`.
Docker publishes ports through its own iptables rules, which `ufw` does not filter, so
with Docker keep `ROUTRIX_PUBLISH_IP` on `127.0.0.1` or a private address.

### Login lockout behind a proxy

Five failed logins within 60 seconds lock out the client for 120 seconds. The client is
the TCP peer, so behind a reverse proxy every client shares the proxy's address and
one lockout bucket.

Behind `cloudflared` (or another local tunnel that sets `CF-Connecting-IP`), start the
server with `--trust-cf-connecting-ip` to count per real client. The header is used
only when the flag is on and the TCP peer is loopback; a missing or invalid header
falls back to the peer address. Do not enable it if the listener can be reached
without going through that tunnel.

Behind any other reverse proxy (Caddy, nginx, Traefik, including one in another
container), set `--trusted-proxy` or `ROUTRIX_TRUSTED_PROXY` to the proxy's address or
range, for example `172.16.0.0/12` for a Docker network. The release bundle sets it for
you: `172.31.240.10` for its Caddy service, or `172.31.240.1` when `setup.sh` is told
the proxy runs on the same host. When the TCP peer is in that
list, the server reads `X-Forwarded-For` from the right, skips entries that are
trusted proxies too, and counts the first other address as the client. Entries further
left are ignored, so a client cannot pick its own bucket. A missing or invalid header
falls back to the peer. `/0` ranges are refused; keep the list to your own proxies.

## Operations

### Health check

`GET /health` answers `200 ok` only when the auth config is loaded and the database
answers a query; otherwise `503 unavailable`. `GET /api/health` only shows that the
process is up: it always answers `204`.

### Memory

On Linux, set `MALLOC_ARENA_MAX=2` in the server's environment (the Docker image already
does). glibc otherwise keeps up to 8 memory pools per CPU core, and each pool holds on to
memory freed after a burst of large requests. In a test with 50 parallel requests of up to
1 MB, idle RSS stayed at 100–107 MB with the default and returned to 51–53 MB with `2`. The
reasons, the numbers and how to choose another value are in
[Running with Docker: Memory](docker.md#memory).

Also set `MALLOC_MMAP_THRESHOLD_=1048576` (with the trailing underscore), as the image does.
Without it, a dashboard login can leave about 19 MB of freed memory in the process. With
systemd:

```ini
[Service]
Environment=MALLOC_ARENA_MAX=2
Environment=MALLOC_MMAP_THRESHOLD_=1048576
```

macOS does not use glibc, so these variables have no effect there.

How much RAM to give the server and how to measure it:
[Performance and RAM](performance.md).

### Restart from the dashboard

**Settings -> Server -> Restart server** (it asks for the dashboard password) restarts
Routrix in place. The server stops taking new requests, waits up to 10 seconds for the
running ones, flushes monitoring history, and then replaces its own process image with the
same binary, arguments and environment (`exec`, Unix only). The process ID does not change,
so systemd and Docker see no exit and no restart count. Dashboard sessions are kept
in memory, so every session signs in again, as after any restart. A request still running after 10 seconds, such as a long
stream, is cut. Use it to give back memory that stays high (see
[Performance and RAM](performance.md#troubleshooting-high-ram)). If the restart fails, the
server logs the error in the console log and keeps serving. Windows builds answer `501`.

### Updates from the dashboard

**Settings -> Updates -> Check for updates** asks GitHub for the newest release, only when
you click. **Update now** works only for the Docker Compose bundle with its update helper
installed; see [Updates from Settings](updates.md). A server
installed as described on this page is updated by hand, and a build without a release
version shows `local build`.

The server never updates itself: it has no access to Docker, and `/api/version/update`
stays removed. `POST /api/system/update` needs a session, a matching `Origin`, the CSRF
token and the dashboard password again. It takes no input and only creates an empty
request file, so through this path a compromised server can at most start an update to the
newest signed release.

### Request size limits

Inference routes (`/v1/chat/completions`, `/v1/messages`, `/v1/messages/count_tokens`,
`/v1/responses`, `/v1/responses/compact`, their `/api/v1/*` aliases and the dashboard
chat) accept JSON bodies up to 128 MiB, read only after the API key or session check;
larger bodies get `413`. Management routes keep a 64 KiB limit.

### Security headers

Every response carries `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`,
`X-Frame-Options: DENY` and a same-origin `Content-Security-Policy` with
`frame-ancestors 'none'`. The CSP does not allow `'unsafe-inline'`: the SvelteKit
bootstrap scripts are allowed by SHA-256 hash, read from `csp-hashes.json`, which
`npm run build` writes into the build directory. Always deploy a complete build
directory; without that file the inline scripts are blocked and the dashboard does not
start.

### Backups

Back up the data directory and `master.key` together; provider secrets in the database
cannot be read without the key. **Settings → Database Backup & Restore** also exports an encrypted
backup (passphrase of at least 12 characters). Export and import ask for the
dashboard password again, or the CLI token (see [Auth flow](auth-flow.md)).

### Moving to another origin

When `ROUTRIX_ORIGIN` is set, it always wins over the origin in `auth.json`. To change
the origin, set `ROUTRIX_ORIGIN` to the new value and restart the server:

```sh
ROUTRIX_ORIGIN=https://new-host.example.com
```

On start the server checks the value (`https://` for any host, `http://` only for
loopback). If it differs from the stored origin, it rewrites `auth.json` atomically with
the new origin and the matching cookie mode, before it listens, and logs
`origin changed from X to Y`. The password, master key and CLI token stay. Everyone is
signed out, because sessions live in memory. An invalid origin stops the server and
leaves `auth.json` unchanged. Without `ROUTRIX_ORIGIN` nothing changes.

If you cannot set the variable, stop the server, move the old `auth.json` (and
`cli-token`) aside, and provision a new one **without** `--key-file`, so the existing
master key and database stay valid:

```sh
mv /var/lib/routrix/auth.json /var/lib/routrix/auth.json.old
mv /var/lib/routrix/cli-token /var/lib/routrix/cli-token.old
/opt/routrix/provision_test_auth /var/lib/routrix/auth.json /path/to/password.txt \
  --cli-token-file /var/lib/routrix/cli-token --origin https://new-host.example.com
```

The new `auth.json` holds a raw session key until the server starts and seals it with
the existing `master.key`.

### Resetting the password

```sh
/opt/routrix/reset_password /var/lib/routrix/auth.json
```

This sets a random password, prints it once and keeps all other data; add `--default`
before the path to set `routrix-password` instead. Restart the server; the next login
has to choose a new password.
