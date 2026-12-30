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
  version (`0.1.1`), the minor line (`0.1`) and `latest`. Its digest is
  [signed](#image-signature), and it carries the [bundle revision](#bundle-revision).
- **Deploy bundle:** `routrix-deploy-vX.Y.Z.tar.gz` with `ROUTRIX_VERSION` pinned to
  the release (see [Running with Docker](docker.md#install-from-a-release)).
- **Server tarball:** `routrix-vX.Y.Z-linux-x86_64.tar.gz` with `server`,
  `provision_test_auth`, `reset_password` and the dashboard.
- **Release notes:** install and upgrade steps from `.github/release-notes.md`,
  followed by the merged pull requests since the previous release.

The tag is created last, after CI, the image, its signature and both archives succeed,
so a failed run leaves no tag behind. Releases run one at a time; when several merges
land while one is running, GitHub keeps only the newest waiting run, and its release
notes cover the changes in between.

## Image signature

The `image` job signs the pushed digest with [cosign](https://docs.sigstore.dev/)
**v3.1.6**, keyless: there is no private key to store, and the certificate names the
workflow that signed. The job then verifies the signature the same way a server does:

```sh
cosign verify \
  --certificate-oidc-issuer https://token.actions.githubusercontent.com \
  --certificate-identity https://github.com/gilanggsb/routrix/.github/workflows/release.yml@refs/heads/main \
  ghcr.io/gilanggsb/routrix@sha256:<digest>
```

- The signature belongs to the digest, not to a tag. Verify and pull by digest.
- A signature does not say that an image is the newest one. Older releases stay
  validly signed.
- Verify with cosign v3: it writes signatures in the Sigstore bundle format, which
  cosign v2 does not read by default.
- Signing records the repository and workflow name in Sigstore's public
  transparency log.
- Renaming the repository, the workflow file or `main` changes the identity, and
  servers that expect the old one reject new releases.

`:<X.Y>` and `:latest` move only after the signature verifies. The exact version
(`:<X.Y.Z>`) is pushed before signing, so a run that fails at signing leaves that tag
in the registry, possibly unsigned, with no git tag and no GitHub release. Do not
install it; re-run the workflow, which publishes the same version again.

To update the pinned versions, change the `sigstore/cosign-installer` commit and
`cosign-release` in `release.yml`, the image and digest `COSIGN_IMAGE` in
`deploy/update-release.sh`, and this section, together.

## Bundle revision

`x-bundle-revision` in `deploy/compose.yaml` is a positive integer. The release reads
it with `scripts/ci/bundle-revision.sh` and puts it on the image as the label
`io.routrix.bundle-revision`; a missing or non-numeric value fails the release. A
server compares it with the revision of its installed bundle, to tell whether a new
image can run with the files it already has.

Add 1 in the same pull request when a new image needs new bundle files: a change to
services, environment variables, volumes, ports, networks or the health check in
`compose.yaml`, or a change in another bundle file that the image depends on. Do not
bump it for comments, documentation or the pinned version. After a bump, users have to
download the new bundle before they can move to that release.

Check the script with `scripts/tests/bundle-revision.sh`.

## Recommended GitHub settings

The signature proves that `release.yml` on `main` built an image. It does not protect
against someone who can change `main`. These settings are not set by this repository:

- Turn on two-factor authentication for every account with write access.
- Protect `main`: require a pull request and passing CI.
- Require a manual approval for releases: create an environment `release` under
  **Settings → Environments** with **Required reviewers**, then add
  `environment: release` to the `image` job in `release.yml`.

## The image's visibility

A new package on GitHub Container Registry can start out private. After the first
release, open the package `routrix` under your profile's **Packages**; if it is
private, use **Package settings → Change visibility → Public**, so `docker pull` works
without signing in.
