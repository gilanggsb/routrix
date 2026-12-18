## Install on a server

These steps run Routrix {{TAG}} from the prebuilt image on a Linux x86_64 server
(Ubuntu or Debian), with the deploy bundle attached below.

1. **Install Docker and `make`** (skip what you already have):

   ```sh
   curl -fsSL https://get.docker.com | sudo sh
   sudo apt install -y make
   sudo usermod -aG docker "$USER"   # then log out and back in
   ```

2. **Download the bundle and check it:**

   ```sh
   curl -fsSLO https://github.com/{{REPOSITORY}}/releases/download/{{TAG}}/routrix-deploy-{{TAG}}.tar.gz
   curl -fsSLO https://github.com/{{REPOSITORY}}/releases/download/{{TAG}}/routrix-deploy-{{TAG}}.tar.gz.sha256
   sha256sum -c routrix-deploy-{{TAG}}.tar.gz.sha256
   tar -xzf routrix-deploy-{{TAG}}.tar.gz && cd routrix
   ```

3. **Answer the setup questions:** `./setup.sh`. Pick one:
   - **This machine only:** the dashboard on `http://127.0.0.1:20127`, reached from the
     server or through an SSH tunnel (`ssh -L 20127:127.0.0.1:20127 your-server`).
   - **A domain with HTTPS:** the bundled Caddy gets a certificate for you.
   - **Your own reverse proxy:** nginx, Traefik or another proxy you already run.

4. **For a domain with Caddy:** point the domain's DNS record (A, and AAAA for IPv6) at
   the server, then open ports 80 and 443. Keep port 20127 closed.

   ```sh
   sudo ufw allow OpenSSH
   sudo ufw allow 80/tcp && sudo ufw allow 443/tcp && sudo ufw allow 443/udp
   sudo ufw enable
   ```

5. **Start it:** `make up`. The first start creates the master key and login settings
   in the Docker volume `routrix-data` and prints a random password once.

6. **Sign in:** `make password` shows that password. Open the dashboard address you
   chose (for example `https://your-domain/dashboard`) and sign in. Routrix asks you to
   choose your own password first.

Lost the password? `make reset-password` prints a new one and keeps your data.

## Everyday commands

| Command | What it does |
| --- | --- |
| `make logs` / `make status` | Follow the logs / show the container state |
| `make down` / `make up` | Stop / start; the data volume stays |
| `make backup` | Save the database and master key to `backups/` |
| `make restore FILE=backups/...` | Replace the data with a backup |
| `make update VERSION=x.y.z` | Back up, then move to another release |

A backup holds the master key, so keep it as private as the server.

## Upgrade from an earlier release

In your bundle folder: `make update VERSION={{VERSION}}`. It pulls the image, backs up
your data first, then restarts. When this release changes `compose.yaml` (see the
changes below), download this release's bundle, copy your `.env` into it, and run
`make up` from there.

## Moving from an older Routrix install

Data from an earlier Docker or `make run` setup (a folder with `auth.json`,
`master.key` and `db/` or `data/`) keeps working, with the same password and dashboard
address. Stop the old Routrix, back up its folder, then copy it into the volume
**before** the first `make up`:

```sh
docker volume create routrix-data
docker run --rm -v /path/to/old-data:/src:ro -v routrix-data:/data debian:bookworm-slim \
  sh -c 'cp -a /src/. /data/ && { [ -d /data/db ] || mv /data/data /data/db; } && chown -R 65532:65532 /data && chmod 700 /data'
```

The dashboard address comes from the old data, not from `.env`. To serve it at a new
address, see "Change the dashboard address" in the bundle's `README.md`.

## Assets

| Asset | What it is |
| --- | --- |
| `routrix-deploy-{{TAG}}.tar.gz` | Docker Compose bundle, pinned to this version. Its `README.md` also covers your own reverse proxy, choosing the first password and removing Routrix. |
| `routrix-{{TAG}}-linux-x86_64.tar.gz` | Server binary, admin tools and dashboard, for running without Docker ([guide](https://github.com/{{REPOSITORY}}/blob/{{TAG}}/docs/deployment.md)). |
| `{{IMAGE}}:{{VERSION}}` | The image (linux/amd64), also tagged with its minor version and `latest`. |
