## Install

Run Routrix from the prebuilt image with the deploy bundle below:

```sh
curl -fsSLO https://github.com/{{REPOSITORY}}/releases/download/{{TAG}}/routrix-deploy-{{TAG}}.tar.gz
tar -xzf routrix-deploy-{{TAG}}.tar.gz && cd routrix
./setup.sh && make up && make password
```

`README.md` in the bundle covers HTTPS with Caddy, your own reverse proxy, backups
and updates.

| Asset | What it is |
| --- | --- |
| `routrix-deploy-{{TAG}}.tar.gz` | Docker Compose bundle, pinned to this version. |
| `routrix-{{TAG}}-linux-x86_64.tar.gz` | Server binary, admin tools and dashboard, for running without Docker. |
| `{{IMAGE}}:{{VERSION}}` | The image (linux/amd64). |

## Upgrade

From an earlier bundle: `make update VERSION={{VERSION}}`. It backs up your data
first. When this release changes `compose.yaml` (see the changes below), download the
new bundle and copy your `.env` into it before running `make up`.

## Changes
