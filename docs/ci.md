# CI and releases

Two GitHub Actions workflows run this repository:

- **CI** (`.github/workflows/ci.yml`) checks the code on every pull request and on
  every push to `development` and `main`.
- **Release** (`.github/workflows/release.yml`) turns every push to `main` into a
  versioned image and GitHub release. [Releasing](releasing.md) covers versions,
  labels and what a release publishes.

## From a branch to a release

Work happens on a branch off `development`, reaches `development` through a pull
request, and ships when `development` is merged into `main`.

```mermaid
flowchart TD
    branch["Branch off development<br/>(feat/..., fix/..., docs/...)"] --> pr1["Pull request into development"]
    pr1 --> ci1{"CI passes?"}
    ci1 -- no --> fix["Push a fix to the branch"] --> ci1
    ci1 -- yes --> dev["Merge into development<br/>(CI runs again on the push)"]
    dev --> pr2["Pull request development → main<br/>(optional label release:minor or release:major)"]
    pr2 --> ci2{"CI passes?"}
    ci2 -- yes --> main["Merge into main"]
    main --> release["Release workflow"]
    release --> out["Tag vX.Y.Z, image on GHCR,<br/>GitHub release with assets"]
```

## CI

A pull request runs seven checks side by side, and it is green once all seven pass. A new
push to the same branch or pull request cancels the run still in progress.

```mermaid
flowchart LR
    trigger(["Pull request, or<br/>release gate on main"]) --> rust & supply & frontend & e2e & smoke
    rust["rust (default), rust (e2e-fixture)<br/>cargo fmt --check<br/>cargo test"]
    supply["supply-chain<br/>cargo deny check<br/>npm audit (high and above)"]
    frontend["frontend<br/>npm run check<br/>unit tests, build"]
    e2e["e2e (fixture), e2e (production)<br/>release build of the server<br/>Playwright suites"]
    smoke["docker-smoke<br/>build the image<br/>run the deploy bundle against it"]
```

| Job | What it checks | Run it locally |
| --- | --- | --- |
| `rust (default)`, `rust (e2e-fixture)` | Every Rust test, without and with the `server/e2e-fixture` feature. `default` also checks formatting. | `make check`, `make test-rust` |
| `supply-chain` | Licences and advisories for Rust crates (`cargo deny`), and known high or critical vulnerabilities in the dashboard's runtime npm packages. | `cargo deny check`, `npm --prefix frontend/web audit --omit=dev --audit-level=high` |
| `frontend` | Svelte typecheck, Node unit tests and a production build of the dashboard. | `make test-unit`, `npm --prefix frontend/web run build` |
| `e2e (fixture)`, `e2e (production)` | The Playwright suites in Chromium against a real server. `fixture` runs `test:e2e`; `production` runs `test:e2e:production-auth` and `test:e2e:dashboard`. | `make test-e2e-fixture`, `make test-e2e-production`, or `make test-e2e` for both |
| `docker-smoke` | Builds the image and runs the `deploy/` bundle against it: first start, generated password, forced password change, backup, `reset-password` and restore. | CI only: `scripts/ci/docker-smoke.sh` deletes the `routrix-data` volume when it finishes. |

A push to `development` runs only `rust`, `frontend` and `warm-cache`, because the
pull request already ran the rest. The daily schedule runs only `supply-chain`.

### Caches

Only `development` and `main` write the Rust and Docker caches. Pull requests read
them, because a cache saved by one pull request is invisible to the others and uses
up the repository's cache limit.

`warm-cache` runs on every push to `development`. It fills the release build cache
that `e2e` reads and the image layers that `docker-smoke` reads. It tests nothing.

A pull request that changes `Cargo.lock` rebuilds the changed dependencies on every
push, so it is slower until it is merged.

CI pins Rust 1.94 and Node.js 22.17, the minimum versions in
[Local development](local-development.md).

## Release

The Release workflow runs on every push to `main`, and by hand from
**Actions → Release → Run workflow** on `main`. Its jobs run one after another, and
only one release runs at a time.

```mermaid
flowchart TD
    trigger(["Push to main, or Run workflow on main"]) --> gate
    gate["gate<br/>runs the whole CI workflow again"] --> version
    version["version<br/>reads the merged pull request's label<br/>and the newest vX.Y.Z tag"] --> image
    image["image<br/>builds linux/amd64, pushes X.Y.Z to GHCR,<br/>signs it, then moves X.Y and latest"] --> release
    release["release<br/>packages the server tarball and deploy bundle,<br/>writes the notes, creates the tag and release"]
```

| Job | What it does |
| --- | --- |
| `gate` | Calls `ci.yml` again on the `main` commit. If any CI job fails, nothing is released. |
| `version` | Picks the part to bump: `patch` by default, `minor` or `major` from a `release:minor` or `release:major` label on the merged pull request, or the part chosen in Run workflow. `scripts/ci/next-version.sh` bumps the newest tag. If the commit already has a release tag, it reuses that version, so re-running a failed release is safe. |
| `image` | Builds the image for `linux/amd64`, pushes `ghcr.io/gilanggsb/routrix` with the exact version, [signs its digest](releasing.md#image-signature) and verifies it, then moves the minor line and `latest` to it. |
| `release` | Builds the server tarball and the deploy bundle (with `ROUTRIX_VERSION` pinned), writes their `.sha256` files and the release notes from `.github/release-notes.md`, then creates the `vX.Y.Z` tag and the GitHub release. |

The tag is created in the last step, so a run that fails anywhere leaves no tag and
no release behind. Fix the problem and push again, or re-run the workflow.
