# Releasing

Day-to-day work goes into `development`. A release is a pull request from
`development` into `main`: every push to `main` runs
`.github/workflows/release.yml`, which works out the next version, builds and pushes
the image, and publishes a GitHub release. Nothing reaches `main` without becoming a
public release, so merge into it only when you mean to ship.

[CI and releases](ci.md) shows each workflow's jobs and the whole flow as diagrams.

## Versions

Versions follow [semantic versioning](https://semver.org) and stay below `1.0.0`
while Routrix is still changing quickly. The workflow bumps the newest `vX.Y.Z` tag:

| The merged pull request into `main` has | Next version |
| --- | --- |
| no release label | patch: `v0.1.0` → `v0.1.1` |
| the label `release:minor` | minor: `v0.1.1` → `v0.2.0` |
| the label `release:major` | major: `v0.2.0` → `v1.0.0` |

The first release is `v0.1.0`. Release `v1.0.0` with `release:major` once Routrix is
ready to be called stable; after that the same labels keep working (`v1.0.1`,
`v1.1.0`, `v2.0.0`).

Add the label before you merge. Create the two labels once under **Issues → Labels**
(or `gh label create release:minor` and `gh label create release:major`); a pull request
without either label is a patch release.

To release by hand, open **Actions → Release → Run workflow**, pick `main` and the
part to bump. When `main` already has a release tag on its newest commit, the workflow
publishes that same version again instead of bumping, so re-running a failed release
is safe.

## What a release publishes

- **Image:** `ghcr.io/gilanggsb/routrix` for `linux/amd64`, tagged with the exact
  version (`0.1.1`), the minor line (`0.1`) and `latest`.
- **Deploy bundle:** `routrix-deploy-vX.Y.Z.tar.gz` with `ROUTRIX_VERSION` pinned to
  the release (see [Running with Docker](docker.md#install-from-a-release)).
- **Server tarball:** `routrix-vX.Y.Z-linux-x86_64.tar.gz` with `server`,
  `provision_test_auth`, `reset_password` and the dashboard.
- **Release notes:** install and upgrade steps from `.github/release-notes.md`,
  followed by the merged pull requests since the previous release.

The tag is created last, after CI, the image and both archives succeed, so a failed
run leaves no tag behind. Releases run one at a time; when several merges land while
one is running, GitHub keeps only the newest waiting run, and its release notes cover
the changes in between.

## The image's visibility

A new package on GitHub Container Registry can start out private. After the first
release, open the package `routrix` under your profile's **Packages**; if it is
private, use **Package settings → Change visibility → Public**, so `docker pull` works
without signing in.
