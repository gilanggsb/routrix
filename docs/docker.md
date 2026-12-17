# Running with Docker

The `Dockerfile` builds a small image (about 60 MB) in three stages: the SvelteKit
dashboard on `node:22`, the Rust binaries on `rust:1`, and a runtime on
`gcr.io/distroless/cc-debian12:nonroot` with no shell, no Node and no Rust toolchain.
The server runs as the unprivileged user `65532`.

## Quick start

```sh
make docker-run
```

Open <http://127.0.0.1:20127/dashboard> and sign in with `routrix-password`; Routrix
asks for a new password first (see [Auth flow](auth-flow.md)).

`make docker-run` does three things:

1. `docker-build`: `docker build -t routrix:local .`
2. `docker-provision`: on the first run, creates `auth.json`, `master.key` and
   `cli-token` inside the host folder `./routrix-data`. Later runs see the files and
   change nothing.
3. Removes any old `routrix` container and starts a new one in the background with
   `--restart unless-stopped`, publishing `127.0.0.1:20127` and mounting the volume
   at `/data`.

Running `make docker-run` again after a `git pull` rebuilds the image and recreates
the container. Your data stays in the volume.

## Make targets

| Target | What it does |
| --- | --- |
| `make docker-build` | Build the image |
| `make docker-provision` | Build, then provision the volume if it is empty |
| `make docker-run` | Build, provision, then (re)start the container |
| `make docker-logs` | Follow the container logs (`docker logs -f`) |
| `make docker-stop` | Stop and remove the container. The volume is kept. |
| `make docker-reset-password` | Set the password in the volume back to `routrix-password` and restart the container if it exists |
| `make docker-clean` | Remove the container and **delete the volume with all data** |

Variables (pass them on the command line, for example
`make docker-run DOCKER_PUBLISH_PORT=8080`):

| Variable | Default | Meaning |
| --- | --- | --- |
| `DOCKER` | `docker` | Container CLI. `podman` may work but is not tested. |
| `DOCKERFILE` | `Dockerfile` | Dockerfile to build |
| `DOCKER_IMAGE` | `routrix:local` | Image tag |
| `DOCKER_BUILD_FLAGS` | empty | Extra `docker build` flags, for example `--no-cache` or `--build-arg` |
| `DOCKER_CONTAINER` | `routrix` | Container name |
| `DOCKER_VOLUME` | `$(CURDIR)/routrix-data` | Host folder (bind mount) at `/data`; owner must be uid 65532. A plain name uses a named volume |
| `DOCKER_PUBLISH_IP` | `127.0.0.1` | Host address to publish on |
| `DOCKER_PUBLISH_PORT` | `20127` | Host port to publish on |
| `DOCKER_ORIGIN` | `http://$(DOCKER_PUBLISH_IP):$(DOCKER_PUBLISH_PORT)` | Dashboard origin written into `auth.json` at provisioning |
| `DOCKER_PASSWORD_FILE` | empty | Host file with the initial password. Empty means the default password. |
| `DOCKER_RUN_FLAGS` | empty | Extra `docker run` flags, for example `-e ROUTRIX_TRUST_CF_CONNECTING_IP=1` |

## Ports and the dashboard origin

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

The origin is fixed when the volume is provisioned. To change it later, provision a
new `auth.json` with the new origin and keep `master.key` and the database (see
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

## Choosing the initial password

By default the volume is provisioned with `routrix-password`, which must be changed at
the first login. To start with your own password:

```sh
printf '%s' 'your-long-password' > ~/routrix-password.txt
chmod 600 ~/routrix-password.txt
make docker-provision DOCKER_PASSWORD_FILE=$HOME/routrix-password.txt
```

The file is read on the host and piped to the provisioning tool, so it does not have
to be readable by the container user. Trailing newlines count as part of the password.
A password other than the default is not forced to change.

## The volume

| Path in the volume | Purpose |
| --- | --- |
| `/data/auth.json` | Auth config (password hash, origin, sealed session key) |
| `/data/master.key` | Master key for the session key and provider secrets |
| `/data/cli-token` | CLI token for re-authenticating sensitive operations |
| `/data/db/` | Database directory (`--data-dir`), holding `db/data.sqlite` and `backups/` |

All files are owned by `65532` with mode `0600`; the server refuses to start
otherwise. That is why the Makefile provisions with a named volume instead of a bind
mount: a host directory or file owned by your user or by root, or with mode `0644`,
makes startup fail.

To read the CLI token:

```sh
docker cp routrix:/data/cli-token ./cli-token
```

To back up, copy the whole volume while the container is stopped, or use the
encrypted backup in **Settings → Database Backup & Restore**. Always keep `master.key` together with the
database.

## Moving to another origin

`make docker-provision` does nothing on a provisioned volume, so changing the origin
is a manual step. The provisioning tool will not overwrite an existing file, so first
move the old `auth.json` and `cli-token` aside (this needs a container with a shell,
for example `busybox`), then provision a new auth config with the existing key:

```sh
make docker-stop
docker run --rm -v "$PWD/routrix-data":/data busybox \
  sh -c 'mv /data/auth.json /data/auth.json.old && mv /data/cli-token /data/cli-token.old'
printf '%s' 'your-long-password' | docker run --rm -i -v "$PWD/routrix-data":/data \
  --entrypoint /app/provision_test_auth routrix:local \
  /data/auth.json /dev/stdin --cli-token-file /data/cli-token \
  --origin https://routrix.example.com --session-lifetime 900
make docker-run
```

Do not pass `--key-file` here: it would create a new master key, and the existing
database could no longer be read. Without `--key-file` the new `auth.json` keeps a raw
session key, and the server seals it with the existing `master.key` at its first
start.

## Without make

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

## Things to know

- The first build compiles the Rust server and takes a few minutes; later builds reuse
  the Docker cache.
- Login lockout counts failed logins per client IP. Behind Docker's port mapping all
  clients may arrive from the same bridge address and share one lockout bucket.
- `GET /health` answers `200 ok` once the auth config is loaded and the database
  answers. The image has no shell or `curl`, so check it from the host:
  `curl -fsS http://127.0.0.1:20127/health`.
