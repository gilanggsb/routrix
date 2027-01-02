# Running with Docker

There are two ways to run Routrix in Docker:

- **[Install from a release](#install-from-a-release):** pull the prebuilt image from
  GitHub Container Registry with the small deploy bundle. This is the way to run it on
  a server.
- **[Build from source](#build-from-source):** build the image from a clone with
  `make docker-*`. Use this to try local changes.

The `Dockerfile` builds a small image (about 60 MB) in three stages: the SvelteKit
dashboard on `node:22`, the Rust binaries on `rust:1`, and a runtime on
`gcr.io/distroless/cc-debian12:nonroot` with no shell, no Node and no Rust toolchain.
The server runs as the unprivileged user `65532`.


## Install from a release

Requirements: Docker with the Compose plugin, `make`, and a Linux x86_64 host (arm64
images come later). Each [release](https://github.com/gilanggsb/routrix/releases) ships
the bundle `routrix-deploy-<tag>.tar.gz` with:

| File | What it is |
| --- | --- |
| `compose.yaml` | The `routrix` service, plus an optional `caddy` service for HTTPS |
| `.env.example` | Settings, with `ROUTRIX_VERSION` pinned to the release |
| `setup.sh` | Asks a few questions and writes `.env` |
| `Makefile` | `make up`, `make password`, `make update`, `make backup`, … |
| `Caddyfile` | Used only when the Caddy option is on |
| `README.md` | The full guide for the bundle |

### Steps

```sh
VERSION=v0.1.0
curl -fsSLO https://github.com/gilanggsb/routrix/releases/download/$VERSION/routrix-deploy-$VERSION.tar.gz
curl -fsSLO https://github.com/gilanggsb/routrix/releases/download/$VERSION/routrix-deploy-$VERSION.tar.gz.sha256
sha256sum -c routrix-deploy-$VERSION.tar.gz.sha256
tar -xzf routrix-deploy-$VERSION.tar.gz && cd routrix
./setup.sh
make up
make password
```

`setup.sh` offers three setups:

1. **Local only:** the dashboard on `http://127.0.0.1:<port>`, reached from the host
   itself or through an SSH tunnel.
2. **Caddy with automatic HTTPS:** asks for a domain, turns on the `caddy` profile and
   serves `https://<domain>`. Point the domain's DNS at the server and open ports 80
   and 443 in the firewall (`sudo ufw allow 80,443/tcp`) before `make up`, so Caddy can
   get a certificate.
3. **Your own reverse proxy:** asks for the public `https://` origin. A proxy on the
   same host reaches Routrix on `127.0.0.1:<port>`; a proxy on another machine needs
   the port published on `0.0.0.0`, which `setup.sh` warns about.

On first start the server creates its auth config and master key in the Docker volume
`routrix-data` and prints a random first password once. `make password` reads it back
from the logs; the first login has to choose a new one (see [Auth flow](auth-flow.md)).

### Everyday commands

| Command | What it does |
| --- | --- |
| `make up` / `make down` | Start (and wait until healthy) / stop |
| `make logs` / `make status` | Follow the logs / show the container state |
| `make password` | Print the first password from the logs |
| `make reset-password` | Set a new random password, printed once; all other data stays |
| `make update VERSION=0.1.1` | Pull the image, back up the volume, pin the version, restart |
| `sudo make install-updater` | Allow **Update now** in Settings; see [Updates from Settings](updates.md) |
| `make backup` | Write `backups/routrix-<date>.tar.gz` with the database and the master key |
| `make restore FILE=backups/…` | Replace the volume with a backup (asks you to type `yes`) |

A backup holds `master.key`, so keep it as private as the server. Running `make` with
no target lists every target.

### Image tags

The image is `ghcr.io/gilanggsb/routrix`, built for `linux/amd64` for each release:

| Tag | Points to |
| --- | --- |
| `0.1.1` | That exact release; the bundle pins this one |
| `0.1` | The newest `0.1.x` release |
| `latest` | The newest release |

Versions stay below `1.0.0` while Routrix is still changing quickly; see
[Releasing](releasing.md).

### Settings in the bundle's `.env`

| Variable | Default | Meaning |
| --- | --- | --- |
| `ROUTRIX_VERSION` | the release | Image tag to run |
| `ROUTRIX_ORIGIN` | `http://127.0.0.1:20127` | Address the browser uses for the dashboard; logins from any other origin are refused |
| `ROUTRIX_PUBLISH_IP` | `127.0.0.1` | Host address the port is published on |
| `ROUTRIX_PORT` | `20127` | Host port |
| `COMPOSE_PROFILES` | empty | `caddy` turns on the Caddy service |
| `ROUTRIX_DOMAIN` | empty | Domain Caddy serves, required with the `caddy` profile |
| `ROUTRIX_TRUSTED_PROXY` | `172.31.240.10` (Caddy) | Proxy addresses whose `X-Forwarded-For` is read; `172.31.240.1` for a proxy on the host |

The compose file puts both services on the network `routrix` (`172.31.240.0/24`), so
Caddy always has the address `172.31.240.10` and a proxy on the host reaches Routrix
from the gateway `172.31.240.1`. See
[Login lockout behind a proxy](deployment.md#login-lockout-behind-a-proxy).

## Build from source

### Quick start

```sh
mkdir -p routrix-data && sudo chown 65532:65532 routrix-data
make docker-run
```

The first `make docker-run` asks a few questions and saves the answers to `.env`.
Press Enter to keep each default:

```text
Host address to publish on [127.0.0.1]:
Host port [20127]:
Dashboard origin (https://<host> behind a TLS proxy) [http://127.0.0.1:20127]:
Data folder (./path or /path) or Docker volume name [./routrix-data]:
Docker network (empty for the default bridge) []:
File with the initial password (empty for the default, changed at first login) []:
```

Open <http://127.0.0.1:20127/dashboard> and sign in with `routrix-password`; Routrix
asks for a new password first (see [Auth flow](auth-flow.md)).

After the questions, `make docker-run`:

1. builds the image (`docker build -t routrix:local .`);
2. on the first run, creates `auth.json`, `master.key` and `cli-token` in the data
   folder. Later runs see the files and change nothing;
3. creates the Docker network if you named one that doesn't exist yet;
4. removes any old `routrix` container and starts a new one in the background with
   `--restart unless-stopped`, publishing the host address and port and mounting the
   data folder at `/data`.

Running `make docker-run` again after a `git pull` rebuilds the image and recreates
the container without asking again. Your data stays in the data folder.

### Make targets

The targets are thin wrappers around `scripts/docker.sh`, which you can also run
directly (`./scripts/docker.sh run`).

| Target | What it does |
| --- | --- |
| `make docker-setup` | Ask the questions again and update `.env` |
| `make docker-config` | Print the settings in effect after `.env` and overrides |
| `make docker-build` | Build the image |
| `make docker-provision` | Build, then provision the data folder if it is empty |
| `make docker-run` | Ask for settings if `.env` has none, then build, provision and (re)start the container |
| `make docker-logs` | Follow the container logs (`docker logs -f`) |
| `make docker-stop` | Stop and remove the container. The data is kept. |
| `make docker-reset-password` | Set a new random password in the data folder, print it, and restart the container if it exists |
| `make docker-clean` | Remove the container. A named volume is **deleted with all data**; a host folder is kept |

### Settings and `.env`

All settings live in `.env` at the repository root, next to the local-development
settings. `.env.example` lists every key with its default; `.env` is ignored by git.

- `make docker-run` asks the questions only when `.env` has no `DOCKER_ORIGIN` line.
  Copying `.env.example` to `.env` counts as configured, so nothing is asked.
- Without a terminal (CI, scripts, `make docker-run < /dev/null`) or with `CI` set,
  nothing is asked: the defaults are used and `.env` is not written.
- A value on the make command line wins over `.env`, for example
  `make docker-run DOCKER_PUBLISH_PORT=8080`. Variables exported in your shell lose
  to `.env` when you go through make.
- Write values without quotes, one `KEY=value` per line. The file is read as text and
  never executed.

| Key | Default | Meaning |
| --- | --- | --- |
| `DOCKER_PUBLISH_IP` | `127.0.0.1` | Host address to publish on |
| `DOCKER_PUBLISH_PORT` | `20127` | Host port to publish on |
| `DOCKER_ORIGIN` | `http://<publish ip>:<publish port>` | Dashboard origin written into `auth.json` at provisioning |
| `DOCKER_VOLUME` | `./routrix-data` | `./path`, `../path`, `~/path` or `/path` is a host folder (bind mount) that must be owned by uid 65532. A plain name is a named Docker volume |
| `DOCKER_NETWORK` | empty | Docker network to join. Empty uses the default bridge. A missing network is created |
| `DOCKER_PASSWORD_FILE` | empty | Host file with the initial password. Empty means the default password. A relative path starts at the repository root |
| `DOCKER_IMAGE` | `routrix:local` | Image tag |
| `DOCKER_CONTAINER` | `routrix` | Container name |
| `DOCKER_BUILD_FLAGS` | empty | Extra `docker build` flags, for example `--no-cache` |
| `DOCKER_RUN_FLAGS` | empty | Extra `docker run` flags, for example `-e ROUTRIX_TRUST_CF_CONNECTING_IP=1` |
| `DOCKERFILE` | `Dockerfile` | Dockerfile to build |
| `DOCKER` | `docker` | Container CLI. `podman` may work but is not tested. |

#### Docker network

Leave `DOCKER_NETWORK` empty unless another container has to reach Routrix by name,
for example a reverse proxy running in Docker. Put both containers on the same network
and point the proxy at `http://routrix:20127`. The port is still published on the host
address as well.

### Ports and the dashboard origin

Inside the container the server always listens on `0.0.0.0:20127`. You choose the host
side with the publish address. The dashboard only accepts logins whose `Origin` header
equals the origin stored in `auth.json`, so that origin has to match the address you
type in the browser.

`DOCKER_ORIGIN` follows the publish address by default, so a different port only needs
the port:

```sh
make docker-run DOCKER_PUBLISH_PORT=8080
# dashboard at http://127.0.0.1:8080, origin http://127.0.0.1:8080
```

To change the origin later, set `ROUTRIX_ORIGIN` to the new value and restart. The
server updates `auth.json` and keeps `master.key` and the database (see
[Moving to another origin](#moving-to-another-origin)).

Plain `http://` origins are accepted only for loopback hosts (`127.0.0.1`, `::1`,
`localhost`). To reach Routrix from other machines, put a TLS reverse proxy in front
and provision with the public `https://` origin:

```sh
make docker-run DOCKER_ORIGIN=https://routrix.example.com
```

Keep the publish address on `127.0.0.1` when the proxy runs on the same host. See
[Deploying on a server](deployment.md) for the proxy side.

The server logs a warning at startup that it listens on `0.0.0.0:20127` with a
loopback-only origin. With the default publish address that is expected: Docker only
exposes the port on the host's loopback interface.

### Choosing the initial password

By default the volume is provisioned with `routrix-password`, which must be changed at
the first login. To start with your own password:

```sh
printf '%s' 'your-long-password' > ~/routrix-password.txt
chmod 600 ~/routrix-password.txt
make docker-provision DOCKER_PASSWORD_FILE=$HOME/routrix-password.txt
```

Or answer the last setup question with the file's path, which saves it to `.env`:

```text
File with the initial password (empty for the default, changed at first login) []: ~/routrix-password.txt
```

The file is read on the host and piped to the provisioning tool, so it does not have
to be readable by the container user. Trailing newlines count as part of the password.
A password other than the default is not forced to change.

### The volume

| Path in the volume | Purpose |
| --- | --- |
| `/data/auth.json` | Auth config (password hash, origin, sealed session key) |
| `/data/master.key` | Master key for the session key and provider secrets |
| `/data/cli-token` | CLI token for re-authenticating sensitive operations |
| `/data/db/` | Database directory (`--data-dir`), holding `db/data.sqlite` and `backups/` |

All files are owned by `65532` with mode `0600`; the server refuses to start
otherwise. That is why a host folder has to be owned by uid 65532 before the first
run (`sudo chown 65532:65532 routrix-data`). `make docker-run` stops with that hint
when it isn't. The check only runs on Linux.

To read the CLI token:

```sh
docker cp routrix:/data/cli-token ./cli-token
```

To back up, copy the whole volume while the container is stopped, or use the
encrypted backup in **Settings → Database Backup & Restore**. Always keep `master.key` together with the
database.

### Moving to another origin

When `ROUTRIX_ORIGIN` is set, it always wins over the origin in `auth.json`. On every
start the server checks it (`https://` for any host, `http://` only for loopback). If it
differs from the stored origin, the server rewrites `auth.json` with the new origin and
the matching cookie mode, then logs `origin changed from X to Y`. The password, master
key, CLI token and database stay. Everyone is signed out, because sessions live in
memory. An invalid origin stops the server and leaves `auth.json` unchanged.

With the bundle, edit `ROUTRIX_ORIGIN` in `.env` (or run `make setup`), then run
`make up`.

With the image run directly, pass the new value and recreate the container:

```sh
docker rm -f routrix
docker run -d --name routrix --restart unless-stopped \
  -e ROUTRIX_ORIGIN=https://routrix.example.com \
  -p 127.0.0.1:20127:20127 -v "$PWD/routrix-data":/data routrix:local
```

If `ROUTRIX_ORIGIN` is not set, the stored origin is used and nothing changes.

### Without make

The same steps with plain `docker` commands:

```sh
docker build -t routrix:local .

# Provision (first time only). The password comes from stdin.
printf '%s' 'routrix-password' | docker run --rm -i -v "$PWD/routrix-data":/data \
  --entrypoint /app/provision_test_auth routrix:local \
  /data/auth.json /dev/stdin --key-file /data/master.key \
  --cli-token-file /data/cli-token --origin http://127.0.0.1:20127 \
  --session-lifetime 900

# Run
docker run -d --name routrix --restart unless-stopped \
  -p 127.0.0.1:20127:20127 -v "$PWD/routrix-data":/data routrix:local
```

The image's default command is
`--auth-config /data/auth.json --data-dir /data/db --key-file /data/master.key`, with
`ROUTRIX_BIND=0.0.0.0:20127` and `ROUTRIX_STATIC_DIR=/app/web` set in the image. Every
server flag in [Deploying on a server](deployment.md#server-options) also works as an
argument or environment variable here.

Reset the password in the volume with:

```sh
docker run --rm -v "$PWD/routrix-data":/data --entrypoint /app/reset_password \
  routrix:local /data/auth.json
docker restart routrix
```

The tool prints a new random password, which has to be changed at the next login. Add
`--default` before the path to set `routrix-password` instead.

### Memory

The image sets `MALLOC_ARENA_MAX=2`. It limits how many memory pools ("arenas") glibc
malloc keeps. By default glibc makes up to 8 per CPU core and gives busy threads their
own. After a burst of large requests each pool keeps its freed memory instead of giving it
back to the system, so the server looks bigger than it is. With 2 pools the freed memory is
reused.

In a test with 3 bursts of 50 parallel requests of 100 KB to 1 MB, idle RSS after the
bursts was 51–53 MB with `2` and 100–107 MB with the glibc default.

Routrix spends most of its time waiting on the network, so the extra lock contention is
not visible in latency.

To change it, set the variable in Compose (`environment:`) or with `docker run -e`:

- Back to the glibc default: set a value of 8 per core (`MALLOC_ARENA_MAX=32` on 4 cores),
  or unset it in a derived image (`ENV MALLOC_ARENA_MAX=`).
- Fewer pools for the smallest footprint: `MALLOC_ARENA_MAX=1` (more contention under load).
- More pools for very high concurrency on many cores: `MALLOC_ARENA_MAX=4` or more.

```yaml
services:
  routrix:
    environment:
      - MALLOC_ARENA_MAX=4
```

The image also sets `MALLOC_MMAP_THRESHOLD_=1048576` (1 MiB; the trailing underscore is part
of the name). Each buffer of 1 MiB or more then comes straight from the system and goes back
as soon as it is freed. By default glibc raises this limit by itself, so the 19 MiB buffer of
a login hash could land in a pool and stay there: about 19 MB more idle RSS after some logins.
`malloc_trim` did not always give it back.

The server also returns freed memory to the system (`malloc_trim`) after the pricing
catalog sync, after each dashboard password check, and when gateway traffic has been quiet
for 30 seconds or more. Sizing (256 MB minimum, 512 MB
recommended), measured peaks and how to measure are in
[Performance and RAM](performance.md).

### Restart from the dashboard

**Settings -> Server -> Restart server** restarts the server inside the running
container. The process keeps its PID, so Docker does not see the container exit: the
container start time and the restart count stay the same, and no `restart:` policy is
involved. Running requests get up to 10 seconds; longer ones are cut. The listening port
and the volume stay as they are. The dashboard polls `/api/health` and reloads when the
server answers again (it gives up after 60 seconds).

### Things to know

- The first build compiles the Rust server and takes a few minutes; later builds reuse
  the Docker cache.
- Login lockout counts failed logins per client IP. Behind Docker's port mapping all
  clients may arrive from the same bridge address and share one lockout bucket. When a
  reverse proxy in front of the container sets `X-Forwarded-For`, set
  `ROUTRIX_TRUSTED_PROXY` to the proxy's address range (for example the Docker network
  `172.16.0.0/12`); see [Login lockout behind a proxy](deployment.md#login-lockout-behind-a-proxy).
- `GET /health` answers `200 ok` once the auth config is loaded and the database
  answers. The image has no shell or `curl`, so check it from the host:
  `curl -fsS http://127.0.0.1:20127/health`, or inside the container with
  `/app/server --health-check` (exit status 0 when healthy), which also works as a
  Compose `healthcheck`.
