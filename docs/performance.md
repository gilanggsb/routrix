# Performance and RAM

This page tells you how much memory Routrix needs, why its RSS goes up and down, and how
to measure it yourself. The numbers come from measured runs on 2026-12-25 to 2026-12-28.
Each table names its setup. For the latest full test (smoke, load, stress, spike and
soak), see [Load test results](#load-test-results).

## Sizing

Routrix spends most of its time waiting on providers, so CPU is rarely the limit.

| Minimum RAM | Recommended | Docker `mem_limit` | CPU |
| --- | --- | --- | --- |
| 256 MB | 512 MB | `256m` or more | 1 core |

The server boots at about 14 MB, stays at 60-85 MB under load and peaked under 100 MB at
more than 5,000 requests/s ([Load test results](#load-test-results)).

## Load test results

Measured on 2026-12-28 with the release Docker image (Linux, glibc, `MALLOC_ARENA_MAX=2`)
on a laptop. The container was limited to 4 cores (`--cpuset-cpus=0-3`) and 2 GB. The
client (`scripts/perf/suite.py`, see [How to measure](#how-to-measure)) ran on the same machine. No traffic went to a provider: the
gateway rows ask for a model that has no provider, so Routrix answers 404 after it checks
auth, reads the body and routes. Privacy scans use `/api/privacy/scan`. Each text is about
2 KB of fake customer data with a name, an address, an email and a phone number. The scan
rows were measured before the [address patterns](privacy-firewall.md#indonesian-address-patterns)
ran on every scan, so they do not include that cost.

| Test | What it does |
| --- | --- |
| Smoke | Each endpoint once. |
| Load | A fixed rate for 60 s. Requests start on time, whatever the latency. |
| Stress | 8 to 256 clients send back to back, 20 s per step. |
| Spike | 20 requests/s, then 256 clients for 15 s, then 20 requests/s again. |
| Soak | Mixed traffic for some minutes, then 90 s idle. |

Result: no server errors in any test (no 5xx, no timeouts, no lost connections).

### Summary

| | Result |
| --- | --- |
| RAM at boot | 14 MB |
| RAM while busy | 60-85 MB |
| RAM peak | under 100 MB |
| Latency p50 / p99 | 1-3 ms / under 10 ms |

### Load (fixed rate, 60 s)

| Workload | Rate | p50 | p90 | p95 | p99 | RAM avg / peak | CPU avg / peak |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Health check | 300/s | 1.0 ms | 1.5 ms | 1.7 ms | 3.2 ms | – | 9 / 162 % |
| Gateway (no provider) | 150/s | 2.6 ms | 3.3 ms | 3.6 ms | 6.3 ms | – | 22 / 32 % |
| Privacy scan, regex only | 150/s | 2.0 ms | 2.5 ms | 2.7 ms | 5.7 ms | 69 / 80 MB | 13 / 23 % |
| Usage list (dashboard read) | 20/s | 3.0 ms | 4.1 ms | 4.3 ms | 6.0 ms | 68 / 71 MB | 3 / 14 % |

The health and gateway rows have no RAM value.

### Stress

| Workload | Clients | Requests/s | p50 | p90 | p99 | RAM peak |
| --- | --- | --- | --- | --- | --- | --- |
| Gateway (no provider) | 8 | 4,396 | 1.8 ms | 2.2 ms | 3.0 ms | – |
| | 32 | 4,221 | 7.4 ms | 8.4 ms | 11.7 ms | – |
| | 128 | 3,828 | 32.5 ms | 37.5 ms | 58.0 ms | 81 MB |
| | 256 | 4,052 | 62.8 ms | 68.4 ms | 77.0 ms | 87 MB |
| Privacy scan, regex only | 8 | 4,972 | 1.5 ms | 2.0 ms | 3.0 ms | 82 MB |
| | 32 | 5,352 | 5.8 ms | 6.8 ms | 10.3 ms | 84 MB |
| | 128 | 5,440 | 22.8 ms | 26.1 ms | 32.4 ms | 84 MB |
| | 256 | 5,331 | 47.1 ms | 53.2 ms | 58.9 ms | 83 MB |

- The server used only about 160-190 % of its 4 cores, so the client on the same laptop is
  the likely limit. The real ceiling is higher.

### Spike

| Phase | Requests/s | p50 | p90 | p99 |
| --- | --- | --- | --- | --- |
| Before (20/s) | 20 | 3.8 ms | 4.9 ms | 7.7 ms |
| Burst (256 clients, 15 s) | 4,247 | 59.5 ms | 64.9 ms | 71.2 ms |
| After (20/s) | 20 | 3.8 ms | 4.9 ms | 7.0 ms |

Latency went back to the same values as before the burst at once.

### VPS (4 vCPU AMD EPYC 2.0 GHz, 8 GB, shared with other services)

The same suite on 2026-12-28, in a separate test container next to the live instance; the
client ran on the same VPS. Slower CPU and neighbor load give higher tails than the laptop.
No server errors.

| Test | Requests/s | p50 | p90 | p99 | RAM peak |
| --- | --- | --- | --- | --- | --- |
| Load gateway 150/s | 150 | 19.8 ms | 254 ms | 876 ms | 44 MB |
| Load privacy scan 150/s | 150 | 9.2 ms | 104 ms | 388 ms | 62 MB |
| Stress gateway, 32 / 256 clients | 600 / 685 | 40 / 298 ms | 102 / 685 ms | 232 / 1,072 ms | 63 / 75 MB |
| Stress privacy scan, 32 / 256 clients | 762 / 1,121 | 25 / 193 ms | 83 / 388 ms | 361 / 604 ms | 77 MB |
| Spike 256 clients | 722 | 313 ms | 530 ms | 867 ms | 84 MB |
| Soak 20 min, 72/s (gateway 50, scan 20, usage 2) | 72 | 7-18 ms | 17-298 ms | 59-2,751 ms | 73-78 MB, flat |

The live instance used 57 MB at the same time.

### macOS (native release build, 8 cores)

The same suite on macOS gave the same picture: no server errors and regex scans up to about
7,200 requests/s. macOS keeps more freed memory in the process than Linux (Docker, VPS)
does. Use the Linux numbers to size a server.

## Earlier measurements

These runs are from 2026-12-25 and 2026-12-26.

### VPS (4 cores, 8 GB, Docker, `MALLOC_ARENA_MAX=2`)

Production build after the memory fixes. Load: waves of 5, 10 and 20 parallel coding-agent
requests (35 in total) through a real provider. All 35 succeeded in every run.

| State | RAM |
| --- | --- |
| Idle | 38 MB |
| Peak during the 35-request waves | 56 MB |

### Docker on a 4-core laptop (Linux image, glibc, `MALLOC_ARENA_MAX=2`)

Fresh data directory. Each row was measured once, so read them as rough values.

| State | Before the fix | Now |
| --- | --- | --- |
| Boot (first 55 s) | 13 MB | 13 MB |
| Pricing catalog sync, peak | 103 MB | 29 MB |
| After the pricing sync | 100 MB | 24-29 MB |
| Each dashboard login | +about 20 MB that stayed | flat (trimmed after the hash) |
| 3 bursts of 50 parallel requests of 100 KB-1 MB, then idle | 100-107 MB (glibc default arenas) | 51-53 MB |

## Latency under load

| Case | Result | Setup |
| --- | --- | --- |
| Gateway overhead | p50 2.6 ms, p99 6.3 ms at 150 requests/s; not visible next to provider time | [Load test results](#load-test-results) |

## What uses RAM and why

- **glibc memory pools (arenas).** By default glibc keeps up to 8 pools per core. After a
  burst each pool holds on to freed memory, so RSS stays high. The image sets
  `MALLOC_ARENA_MAX=2`; see [Running with Docker: Memory](docker.md#memory).
- **Pricing catalog sync.** Once a day (by default) the server downloads the models.dev
  catalog (about 7.5 MB of JSON, 10,000+ models) and parses it. It parses straight into
  small structs and trims the heap after, so the peak is about 29 MB. See
  [Pricing sync](pricing-sync.md).
- **Argon2id password hashing.** Each dashboard login, password change or re-auth hashes
  with about 19 MiB. The server trims the heap after each hash. That alone sometimes left the
  19 MiB in a pool, so the image also sets `MALLOC_MMAP_THRESHOLD_`; see
  [Running with Docker: Memory](docker.md#memory).
- **Privacy catalog and tokenizer.** Regex rules and the token counter load once, on first
  use (about 7 MB, measured on 2026-12-30).

"Trim" means `malloc_trim(0)`: glibc gives free pages back to the system. The server trims
after the pricing sync, after a password hash, and when gateway traffic goes quiet. It runs
only on Linux with glibc; on macOS it does nothing.

The quiet check runs every 30 seconds. It trims once when no provider request has been active
or started for at least 30 seconds. Under constant traffic it trims about every 10 minutes. The first
trim, and each later one that frees 1 MiB or more, writes a log line:

```
[info] memory: heap trim: RSS 61 MiB -> 34 MiB in 3 ms
```

Measured on 2027-01-01 (arm64 Linux container, fake provider, 3 rounds of 3 waves of 50
parallel 500 KB requests; the default key limit let 10 per wave through). RSS 75 seconds after
each round was 37, 35 and 30 MB with the quiet trim, and 37, 78 and 74 MB without it.

## Settings that change RAM

| Setting | Default | Lower value | Higher value |
| --- | --- | --- | --- |
| `MALLOC_ARENA_MAX` (env, Linux) | `2` in the image | `1`: smallest RSS, more lock contention | `4`+: for many cores and very high concurrency, more RSS after bursts |
| `MALLOC_MMAP_THRESHOLD_` (env, Linux) | `1048576` in the image | `131072`: more system calls, no RSS gain measured | Unset: glibc raises it by itself, and a login can leave about 19 MB behind |
| Pricing sync interval (Settings, `pricingSyncIntervalHours`) | 24 h | 6-12 h: short peak more often | 168 h: fewer peaks; or turn auto-sync off |

## How to measure

### Full suite (smoke, load, stress, spike, soak)

`scripts/perf/suite.py` runs the tests in [Load test results](#load-test-results). It needs
Python 3 and `aiohttp` (`pip install aiohttp`). It sends no request to a provider, so it
costs nothing.

```sh
export ROUTRIX_PASSWORD=...   # dashboard password of the test server
scripts/perf/suite.py --base http://127.0.0.1:20127 --container routrix --out results.json
```

- `--pid <pid>` or `--container <name>` adds RSS and CPU to each row. Without it you get
  latency only.
- `--tests smoke,load` picks tests; `--soak-minutes 30` makes the soak longer; `--quick`
  runs short steps to check the setup.
- Each step prints one JSON line: requests/s, error %, 429 %, p50/p90/p95/p99/max in ms, and
  RSS/CPU average and peak. `--out` saves all rows.
- The suite changes no server setting. Still, run it against a test server, not one that
  serves real traffic.

### Waves through a real provider

The other scripts in `scripts/perf/` need only a shell and Python 3. They run the wave test
from [Earlier measurements](#earlier-measurements).

1. Start Routrix and note the container name or the process id.
2. In one terminal, record memory:

   ```sh
   scripts/perf/rss-sample.sh routrix 2 | tee rss.log
   ```

3. In another terminal, send waves of requests. Use an API key you made for this test:

   ```sh
   export ROUTRIX_API_KEY=...   # your test key
   scripts/perf/load.py --base http://127.0.0.1:20127 --model <model> --waves 5,10,20
   ```

   Add `--pii` to put a fake name and address in each prompt, so the privacy firewall has
   something to scan. `--size-kb` sets the prompt size. Each wave prints one JSON line: status
   codes, average and max latency.

4. Read `rss.log` for the boot value, the peak and the value after the waves.

Tips:

- Point the waves at a cheap model, or at a combo you made for testing. Every request goes
  to a real provider and costs money.
- Run each case a few times. One run can be off by 10-20 %.
- On macOS, RSS is lowered by memory compression. Use `footprint <pid>` or `vmmap` for the
  honest number. Trim does nothing there, so freed memory comes back more slowly.

## Troubleshooting high RAM

| What you see | Likely cause | What to do |
| --- | --- | --- |
| RSS stays 50-100 MB above idle after a burst | glibc pools hold freed memory | Check that `MALLOC_ARENA_MAX=2` is set (the image does it; systemd needs it, see [Deploying: Memory](deployment.md#memory)) |
| RSS stays high more than a minute after traffic stopped | Memory is still in use, or free pages are too fragmented to return | Look for `heap trim` lines in the server log. To reset it: **Settings -> Server -> Restart server**: same PID, RSS back to the boot value ([details](deployment.md#restart-from-the-dashboard)) |
| RSS jumps once a day | Pricing catalog sync | Normal: it goes back within seconds. Lower the interval or turn auto-sync off if you need flat RAM |
| Server killed during a burst (exit 137) | Container memory limit too low | Raise `mem_limit` (large request bodies are held in memory) |
| RSS on macOS looks very different from Linux | Memory compression; no trim on macOS | Read `footprint`, not RSS |
