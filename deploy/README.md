# Routrix with Docker Compose

This folder runs the prebuilt Routrix image from
`ghcr.io/gilanggsb/routrix` with Docker Compose. You do not need the source code,
Rust or Node.

| File | What it is |
| --- | --- |
| `compose.yaml` | The Routrix service, and an optional Caddy service for HTTPS. |
| `.env.example` | Settings. `setup.sh` copies it to `.env` and fills it in. |
| `setup.sh` | Asks how you reach the dashboard and writes `.env`. |
| `Makefile` | Short commands for start, stop, password, backup, restore and update. |
| `Caddyfile` | Caddy's config, used only with `COMPOSE_PROFILES=caddy`. |
| `update-*`, `compose.updater.yaml` | The optional helper behind [Update now](#update-from-settings). Not used until you install it. |

## Requirements

- A Linux server or PC with Docker Engine and the Compose plugin:
  `docker compose version` must work. See <https://docs.docker.com/engine/install/>.
- `make` is optional. Every target is listed below with the plain command.
- Images are built for `linux/amd64` only for now.

## Install

1. **Download the bundle** from the release page and check it:

   ```sh
   VERSION=v0.1.0
   curl -fsSLO "https://github.com/gilanggsb/routrix/releases/download/$VERSION/routrix-deploy-$VERSION.tar.gz"
   curl -fsSLO "https://github.com/gilanggsb/routrix/releases/download/$VERSION/routrix-deploy-$VERSION.tar.gz.sha256"
   sha256sum -c "routrix-deploy-$VERSION.tar.gz.sha256"
   tar -xzf "routrix-deploy-$VERSION.tar.gz"
   cd routrix
   ```

2. **Answer the setup questions:** `./setup.sh`. It asks whether you open the
   dashboard only on this machine, at a domain with HTTPS from the bundled Caddy, or
   through a reverse proxy you already run, and writes `.env`.

3. **For a domain with Caddy:** point the domain's DNS record (A, and AAAA for IPv6)
   at the server, and open ports 80 and 443 in the firewall. Caddy needs both to get
   a certificate from Let's Encrypt. Keep port 20127 closed: Routrix listens on
   `127.0.0.1` only.

   ```sh
   sudo ufw allow 80/tcp && sudo ufw allow 443/tcp && sudo ufw allow 443/udp
   ```

4. **Start it:** `make up` (or `docker compose up -d --wait`). The first start creates
   the master key and the login settings in the `routrix-data` volume, then prints a
   random password once.

5. **Sign in:** `make password` shows that password. Open the dashboard address from
   `.env` (`ROUTRIX_ORIGIN`) and sign in. Routrix asks you to choose your own password
   before anything else.

The password is in the container's log until the container is removed (`make down`).
If you lose it before signing in, run `make reset-password`.

## Commands

| make | Without make | What it does |
| --- | --- | --- |
| `make setup` | `./setup.sh` | Ask the setup questions again and update `.env`. |
| `make up` | `docker compose up -d --wait` | Start, and wait until Routrix is healthy. |
| `make down` | `docker compose down` | Stop and remove the containers. Data is kept. |
| `make status` | `docker compose ps` | Show the containers and their health. |
| `make logs` | `docker compose logs -f --tail=200` | Follow the logs. |
| `make password` | `docker compose logs routrix \| grep 'initial password'` | Show the password from the first start. |
| `make reset-password` | see [Forgot the password](#forgot-the-password) | Set a new random password. |
| `make backup` | see [Backup and restore](#backup-and-restore) | Save all data to `backups/`. |
| `make restore FILE=...` | see [Backup and restore](#backup-and-restore) | Replace all data with a backup. |
| `make update VERSION=...` | see [Update](#update) | Back up, then move to another version. |
| `sudo make install-updater` | `sudo ./update-install.sh install` | Allow [updates from Settings](#update-from-settings). |
| `sudo make uninstall-updater` | `sudo ./update-install.sh uninstall` | Remove the update helper. Backups are kept. |

## Settings

| Variable | Default | Meaning |
| --- | --- | --- |
| `ROUTRIX_ORIGIN` | required | The address you open the dashboard at, scheme and host (and port), no path. `http://` works only for `127.0.0.1`, `::1` or `localhost`; anything else needs `https://`. Applied on every start: it always wins over the stored address. |
| `ROUTRIX_VERSION` | the bundle's version | Image tag. `latest` follows the newest release; the bundle pins its own version. |
| `ROUTRIX_PUBLISH_IP` | `127.0.0.1` | Host address the Routrix port is published on. |
| `ROUTRIX_PORT` | `20127` | Host port. |
| `COMPOSE_PROFILES` | empty | `caddy` starts Caddy on ports 80 and 443. |
| `ROUTRIX_DOMAIN` | empty | Domain Caddy serves and gets a certificate for. |
| `ROUTRIX_DATA_VOLUME` | `routrix-data` | Volume that holds the data. |
| `COMPOSE_PROJECT_NAME`, `ROUTRIX_SUBNET_PREFIX` | `routrix`, `172.31.240` | Set these and `ROUTRIX_DATA_VOLUME` (and another `ROUTRIX_PORT`) only for a [second deployment](#a-second-deployment-for-testing). |
| `ROUTRIX_TRUSTED_PROXY` | the Caddy service | Addresses or ranges of reverse proxies whose `X-Forwarded-For` header is trusted for login lockout. |

Routrix locks out a client for two minutes after five failed logins in a minute. It
counts per visitor only when it trusts the proxy in front of it; otherwise every
visitor shares the proxy's address. The bundled Caddy is trusted by default.

## Behind your own reverse proxy

Choose option 3 in `./setup.sh`. For a proxy on the same machine it publishes Routrix
on `127.0.0.1:20127` and trusts `172.31.240.1`, the address that connections from the
host arrive from. The proxy must:

- forward to `http://127.0.0.1:20127` and pass the browser's `Origin` header unchanged,
- set `X-Forwarded-For`,
- allow request bodies up to 128 MiB,
- not buffer responses, because chat and the live pages use server-sent events.

For nginx:

```nginx
location / {
    proxy_pass http://127.0.0.1:20127;
    proxy_set_header Host $host;
    proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for;
    proxy_http_version 1.1;
    proxy_buffering off;
    client_max_body_size 128m;
}
```

## Update

```sh
make update VERSION=0.1.1
```

This pulls the new image first, backs up the data, saves the version in `.env`, and
restarts. Without `VERSION` it pulls the tag already in `.env` again. Read the release
notes first: when `compose.yaml` changes, download the new bundle and copy your
`.env` into it.

Without make:

```sh
ROUTRIX_VERSION=0.1.1 docker compose pull
# back up as below, then set ROUTRIX_VERSION=0.1.1 in .env
docker compose up -d --wait
```

## Update from Settings

**Settings -> Updates** always has **Check for updates**. **Update now** appears there
only after you install the update helper, once, in this folder:

```sh
sudo make install-updater
```

It needs Linux with systemd, and restarts Routrix once. The container never gets access
to Docker. It can only leave an empty request file in a folder; the helper, a root
service on the host, decides what happens:

1. It finds the newest official release. It never installs an older or equal version,
   and waits 10 minutes between attempts.
2. It checks that the image is signed by this repository's release workflow, and pulls
   exactly the image that was checked.
3. It stops Routrix, saves `backups/routrix-<date>-update-<old version>.tar.gz`, and
   starts the new version.
4. If the new version is not healthy, it puts back the previous version **and** its
   data. Everything up to step 3 leaves the running Routrix untouched.

Every dashboard session signs in again after an update. Chats and API calls that are
running when Routrix stops are cut.

Good to know:

- The log is in `journalctl -u routrix-updater` (`<project>-updater` for another
  `COMPOSE_PROJECT_NAME`).
- Update backups are never deleted for you. They hold the master key; remove old ones
  yourself.
- A release that needs new bundle files is refused with a message. Download that bundle,
  copy your `.env` into it, run `make up`, then `sudo make install-updater` again.
- Run `sudo make install-updater` again as well when you move this folder.
- Do not run `make backup`, `make restore` or `make update` while an update runs.
- The helper runs Docker as root with the `compose.yaml` and `.env` in this folder.
  Whoever can change these files controls the server, so keep the folder writable only
  for people you trust with root.

### If the rollback failed too

The log and Settings then say that the rollback failed. The backup is kept, and the
helper does not try again by itself. The file below names the version (`OLD_REF`) and
the backup (`BACKUP`):

```sh
sudo cat /var/lib/routrix-updater/private/failed-update
```

Set `ROUTRIX_VERSION` in `.env` to the `OLD_REF` value first, then run
`make restore FILE=backups/<BACKUP value>`.

### A second deployment for testing

To try an update without touching your real data, unpack the bundle in another folder and
set `COMPOSE_PROJECT_NAME`, `ROUTRIX_DATA_VOLUME`, `ROUTRIX_SUBNET_PREFIX` and
`ROUTRIX_PORT` in its `.env` to values the first one does not use. It gets its own
helper, for example `routrix-test-updater`.

## Backup and restore

`make backup` stops Routrix for a few seconds, because the database is SQLite, and
writes `backups/routrix-YYYYMMDD-HHMMSS.tar.gz`. The file holds the master key and
every provider secret, so keep it as safe as a password.

```sh
docker compose stop routrix
docker run --rm -v routrix-data:/data:ro -v "$PWD/backups":/backup debian:bookworm-slim \
  tar -czf /backup/routrix-manual.tar.gz --numeric-owner -C /data .
docker compose start routrix
```

`make restore FILE=backups/routrix-....tar.gz` asks you to type `yes`, then replaces
everything in the `routrix-data` volume with the backup and starts Routrix again.

## Forgot the password

`make reset-password` prints a new random password, which has to be changed at the
next login. Your data stays. Without make:

```sh
docker compose stop routrix
docker compose run --rm --no-deps --entrypoint /app/reset_password routrix /data/auth.json
docker compose up -d --wait
```

## Change the dashboard address

`ROUTRIX_ORIGIN` always wins over the address stored in the data volume. To move to a
new address, change `ROUTRIX_ORIGIN` (and `ROUTRIX_DOMAIN` with Caddy) in `.env`, or
run `make setup`, then run `make up`.

On start the server checks the new address (`https://` for any host, `http://` only for
loopback). If it differs from the stored one, the server saves the new address and
logs `origin changed from X to Y`. Your password, master key, CLI token and data stay.
Everyone is signed out. An invalid address stops the server and changes nothing.

## Choose the first password yourself

By default the first start prints a random password. To set your own instead, before
the first start create `compose.override.yaml` next to `compose.yaml`:

```yaml
services:
  routrix:
    environment:
      ROUTRIX_INITIAL_PASSWORD_FILE: /run/routrix/initial-password
    volumes:
      - ./initial-password:/run/routrix/initial-password:ro
```

Write the password to `initial-password` (at least 8 characters) and let the
container user read it: `sudo chown 65532 initial-password && chmod 400
initial-password`. Delete both files after the first start.

## Remove Routrix

Run `sudo make uninstall-updater` first if you installed the update helper.
`docker compose down` stops Routrix and keeps the data. To delete the data as well, after a
backup if you want one: `docker volume rm routrix-data routrix-caddy-data routrix-caddy-config`.
