# Updates from Settings

**Settings -> Updates** checks GitHub for a newer Routrix release and, on a server with
the update helper, installs it. This page explains how it works. To install the helper
or repair a failed update, see
[Update from Settings](../deploy/README.md#update-from-settings).

## What you can do on each install

| Install | Check for updates | Update now |
| --- | --- | --- |
| Release image with the deploy bundle and the helper | Yes | Yes |
| Release image without the helper | Yes, shows `make update VERSION=...` | No |
| Local build (`make docker-run`, `make run`) | Shows the newest release as information only | No |

A build is a release only when the release workflow built it: that workflow passes the
version into the binary. Every other build shows `local build` and its commit.

## Who does what

The app is not trusted with Docker. It can only leave an empty request file; a root
service on the host, the update helper, makes every decision.

```mermaid
flowchart LR
    Browser["Browser<br/>Settings -> Updates"] -->|"session, CSRF, password"| App

    subgraph Server
        subgraph Container["Routrix container (no Docker access)"]
            App["Routrix server"]
        end
        Request[("request/<br/>app can write")]
        Status[("status/status.json<br/>app can only read")]
        Path["systemd .path unit"]
        Helper["Update helper (root)"]
        Docker["Docker"]
    end

    App -->|"creates an empty file"| Request
    Request -->|"file appears"| Path
    Path -->|"starts"| Helper
    Helper -->|"writes progress"| Status
    Status -->|"polled every 2 s"| App
    Helper -->|"pull, stop, back up, start"| Docker
    Helper -->|"newest release"| GitHub["GitHub releases"]
    Helper -->|"digest and signature"| GHCR["ghcr.io"]
```

The two folders are in `/var/lib/routrix-updater/` on the host and `/updater/` in the
container. The helper never reads the request file, so nothing in it can change what is
installed.

## Check for updates

GitHub is contacted only when you click, never in the background.

```mermaid
sequenceDiagram
    participant B as Browser
    participant R as Routrix
    participant G as GitHub
    B->>R: POST /api/system/update/check
    Note over R: session, Origin and CSRF
    alt answer from the last 10 minutes
        R->>R: use the cached release
    else
        R->>G: GET releases/latest
        G-->>R: tag_name
        R->>R: accept only vX.Y.Z, then cache it
    end
    R-->>B: current, latest, updateAvailable, notesUrl
```

If GitHub cannot be reached or limits the requests, the card shows an error and Routrix
keeps running.

## Update now

```mermaid
sequenceDiagram
    actor U as You
    participant B as Browser
    participant R as Routrix
    participant H as Update helper
    participant D as Docker
    U->>B: Update now, dashboard password
    B->>R: POST /api/system/update
    Note over R: session, Origin, CSRF and password<br/>are checked before any file is touched
    R->>H: empty request file
    R-->>B: 202
    loop every 2 seconds
        B->>R: GET /api/system/update
        R-->>B: current step
    end
    H->>H: find the release, verify the signature
    H->>D: pull the verified digest
    H->>D: stop Routrix
    Note over B,R: the server does not answer now,<br/>the page keeps checking
    H->>D: back up the data
    H->>D: start the new version, wait until healthy
    H->>R: status succeeded or rolled_back
    B->>R: GET /api/system/update
    R-->>B: 401, sessions live in memory
    U->>B: sign in again
    B-->>U: result of the update
```

## What the helper decides

Every check above **Stop Routrix** runs while the server is still up. If one of them
fails, the running version is not touched.

```mermaid
flowchart TD
    Start(["Request file appears"]) --> Remove["Remove the request without reading it"]
    Remove --> Cooldown{"10 minutes since<br/>the last attempt?"}
    Cooldown -- "no" --> Failed
    Cooldown -- "yes" --> Newer{"Newest release is newer<br/>than the running one?"}
    Newer -- "no" --> Failed
    Newer -- "yes" --> Signed{"Digest signed by<br/>release.yml on main?"}
    Signed -- "no" --> Failed
    Signed -- "yes" --> Pull["Pull that exact digest"]
    Pull --> Fits{"Labels match the version and<br/>the installed bundle?"}
    Fits -- "no" --> Failed
    Fits -- "yes" --> Disk{"Enough disk space<br/>for a backup?"}
    Disk -- "no" --> Failed
    Disk -- "yes" --> Stop["Stop Routrix"]
    Stop --> Backup{"Backup written<br/>and readable?"}
    Backup -- "no" --> Restart["Start the old version,<br/>data unchanged"]
    Restart --> Failed(["failed: old version keeps running"])
    Backup -- "yes" --> New{"New version healthy<br/>within 180 s?"}
    New -- "yes" --> Succeeded(["succeeded"])
    New -- "no" --> Rollback["Restore the old image<br/>and its data together"]
    Rollback --> Old{"Old version healthy?"}
    Old -- "yes" --> RolledBack(["rolled_back"])
    Old -- "no" --> Manual(["failed: backup kept, repair by hand"])
```

- Routrix stays stopped from before the backup until the new version starts, so a
  rollback loses no data.
- Image and data go back together, because a new version may have migrated the database.
- After a reboot or crash in the middle, the helper finishes or rolls back at the next
  boot. It keeps a marker with the phase, both versions and the backup name.
- After a failed rollback it stops trying. See
  [If the rollback failed too](../deploy/README.md#if-the-rollback-failed-too).

## Why a release can be trusted

```mermaid
flowchart LR
    Merge["Merge into main"] --> Build["release.yml builds<br/>and pushes X.Y.Z"]
    Build --> Sign["cosign signs the digest<br/>(no stored key)"]
    Sign --> Verify["Verify the signature"]
    Verify --> Tags["Move X.Y and latest"]
    Tags --> Release["Create the tag<br/>and GitHub release"]
    Release -.->|"later, on your server"| Helper["Helper verifies the same identity<br/>before it pulls"]
```

If signing fails, there is no GitHub release, so no server finds that version. See
[Image signature](releasing.md#image-signature).

What stays a risk: someone who takes over the GitHub repository or its CI could sign a
bad release. Use the [recommended GitHub settings](releasing.md#recommended-github-settings).

## API

All routes need a dashboard session. `POST` also needs a matching `Origin` and the CSRF
token.

| Route | Answer |
| --- | --- |
| `GET /api/system/version` | `version`, `commit` and `channel` (`release` or `local`) |
| `POST /api/system/update/check` | `current`, `latest`, `updateAvailable`, `notesUrl`; `502` or `503` when GitHub fails |
| `GET /api/system/update` | `available`, `requested` and the helper's `status`; `reason` when not available |
| `POST /api/system/update` | Also needs the password. `202` accepted, `409` already waiting or running, `501` local build or no helper |

`status` holds `state` (`idle`, `running`, `succeeded`, `rolled_back`, `failed`), `step`
(`check`, `verify`, `download`, `backup`, `start`, `rollback`), `from`, `to`, `message`
and `updatedAt`. A `running` status older than an hour is reported as `failed`.

The old `/api/version/update` stays removed.

## Where the code is

| Part | File |
| --- | --- |
| Version of the build | `apps/server/src/features/system/version.rs` |
| Check for updates | `apps/server/src/features/system/update_check.rs` |
| Update request and status | `apps/server/src/features/system/update_apply.rs` |
| Settings card | `frontend/web/src/features/settings/ui/UpdateCard.svelte` |
| Helper | `deploy/update-helper.sh`, `update-lib.sh`, `update-release.sh` |
| Helper installation | `deploy/update-install.sh`, `compose.updater.yaml` |
| Helper tests | `scripts/tests/update-helper.sh` |
