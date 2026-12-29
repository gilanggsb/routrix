# Performance and RAM

This page tells you how much memory Routrix needs, why its RSS goes up and down, and how
to measure it yourself. The numbers come from measured runs on 2026-12-25 to 2026-12-28.
Each table names its setup. For the latest full test (smoke, load, stress, spike and
soak), see [Load test results](#load-test-results).

## Sizing

Routrix spends most of its time waiting on providers, so CPU is rarely the limit. RAM
depends on one thing: whether the optional NER model ([Names and addresses](ner.md)) is on.

| Setup | Minimum RAM | Recommended | Docker `mem_limit` | CPU |
| --- | --- | --- | --- | --- |
| Without NER | 256 MB | 512 MB | `256m` or more | 1 core |
| With NER | 1 GB | 1.5 GB | `1g` or more | 2 cores or more (a scan uses up to 4 threads) |

- Without NER the server boots at about 14 MB, stays at 60-85 MB under load and peaked
  under 100 MB at more than 5,000 requests/s ([Load test results](#load-test-results)).
- With NER the load tests peaked at about 600 MB (Memory: Lower memory) to 670 MB (Faster) with
  2 KB texts, and a burst of 10 x 20 KB texts at about 500 MB. Real coding-agent traffic
  sends longer chat histories: on the VPS it peaked at about 1.2 GB before the batch dropped
  to 120, so expect up to about 0.8 GB there now. The VPS load test with 2 KB texts peaked at about
  730 MB ([VPS with NER](#vps-with-ner-same-vps-2-parallel-scans)).
- The NER minimum is the expected peak of about 0.8 GB plus about 25 % room. A limit under
  the peak can kill the server (OOM) during a burst, not when it is idle.
- Disk: about 240 MB more for the NER files under `<data dir>/ner/files/`.

## Load test results

Measured on 2026-12-28 with the release Docker image (Linux, glibc, `MALLOC_ARENA_MAX=2`)
on a laptop. The container was limited to 4 cores (`--cpuset-cpus=0-3`) and 2 GB. The
client (`scripts/perf/suite.py`, see [How to measure](#how-to-measure)) ran on the same machine. No traffic went to a provider: the
gateway rows ask for a model that has no provider, so Routrix answers 404 after it checks
auth, reads the body and routes. Privacy scans use `/api/privacy/scan`. Each text is about
2 KB of fake customer data with a name, an address, an email and a phone number.

| Test | What it does |
| --- | --- |
| Smoke | Each endpoint once. |
| Load | A fixed rate for 60 s. Requests start on time, whatever the latency. |
| Stress | 8 to 256 clients send back to back, 20 s per step. |
| Spike | 20 requests/s, then 256 clients for 15 s, then 20 requests/s again. |
| Soak | Mixed traffic for 10 minutes, then 90 s idle. |

Result: no server errors in any test (no 5xx, no timeouts, no lost connections). The only
other answer is 429 from the scan preview when every NER slot is busy (stress with 4 and
8 clients).

### Summary

| | Without NER | With NER |
| --- | --- | --- |
| RAM at boot | 14 MB | 14 MB (the model loads on the first scan) |
| RAM while busy | 60-85 MB | 490-560 MB |
| RAM peak | under 100 MB | about 600 MB (1 parallel scan), about 670 MB (2) |
| RAM after the idle unload | – | 65-90 MB |
| Latency p50 / p99 | 1-3 ms / under 10 ms | fresh 2 KB scan 0.74 s; cached text 2 ms |
| First scan (model load) | – | 1.85 s |

### Load (fixed rate, 60 s)

| Workload | Rate | p50 | p90 | p95 | p99 | RAM avg / peak | CPU avg / peak |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Health check | 300/s | 1.0 ms | 1.5 ms | 1.7 ms | 3.2 ms | – | 9 / 162 % |
| Gateway (no provider) | 150/s | 2.6 ms | 3.3 ms | 3.6 ms | 6.3 ms | – | 22 / 32 % |
| Privacy scan, regex only | 150/s | 2.0 ms | 2.5 ms | 2.7 ms | 5.7 ms | 69 / 80 MB | 13 / 23 % |
| Usage list (dashboard read) | 20/s | 3.0 ms | 4.1 ms | 4.3 ms | 6.0 ms | 68 / 71 MB | 3 / 14 % |
| NER scan, new text | 1/s | 740 ms | 762 ms | 796 ms | 815 ms | 495 / 526 MB | 149 / 199 % |
| NER scan, cached text | 150/s | 1.9 ms | 2.9 ms | 3.3 ms | 5.8 ms | 489 MB | 13 / 147 % |

The health and gateway rows have no RAM value: the NER model from the smoke test was
still loaded, so their RSS shows the model, not the workload.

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
| NER scan, new text, 2 parallel scans | 1 | 1.3 | 743 ms | 795 ms | 1,569 ms | 599 MB |
| | 2 | 1.5 | 1,324 ms | 1,354 ms | 1,390 ms | 654 MB |
| | 4 | 1.6 + 429 for the rest (86 %) | 1,317 ms | 1,338 ms | 1,340 ms | 664 MB |
| | 8 | 1.6 + 429 for the rest (95 %) | 1,322 ms | 1,356 ms | 1,380 ms | 671 MB |

- Without NER, the server used only about 160-190 % of its 4 cores, so the client on the
  same laptop is the likely limit. The real ceiling is higher.
- One NER scan already uses about 2 cores. A second parallel scan adds about 15 %
  throughput, makes each scan about 1.8 times slower and adds about 55 MB to the peak.
  1 parallel scan (Memory: Lower memory) suits a small server where latency and RAM matter more.
- The scan preview answers 429 when no slot is free. Chat requests through the gateway
  wait for a slot instead (at most 30 s).

### Spike

| Phase | Requests/s | p50 | p90 | p99 |
| --- | --- | --- | --- | --- |
| Before (20/s) | 20 | 3.8 ms | 4.9 ms | 7.7 ms |
| Burst (256 clients, 15 s) | 4,247 | 59.5 ms | 64.9 ms | 71.2 ms |
| After (20/s) | 20 | 3.8 ms | 4.9 ms | 7.0 ms |

Latency went back to the same values as before the burst at once.

### Soak (10 minutes)

Traffic: gateway 50/s, usage list 2/s, cached NER scans 10/s and new NER scans 0.5/s
(62.5 requests/s in total, about 37,500 requests).

| Minute | p50 | p90 | p99 | Max | RAM | CPU avg |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | 2.5 ms | 3.9 ms | 9.9 ms | 816 ms | 564 MB | 83 % |
| 2-10 | 2.4-2.8 ms | 3.7-5.1 ms | 9.0-12.3 ms (59 ms once) | 750-1,110 ms | 556-557 MB | 80-86 % |
| 90 s idle after | – | – | – | – | 88 MB | – |

- RAM stayed flat from minute 2 to minute 10, so there is no sign of a leak.
- Latency did not drift. The max values are the new NER scans.
- After the idle unload, RSS went back to 88 MB.

### VPS without NER (4 vCPU AMD EPYC 2.0 GHz, 8 GB, shared with other services)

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

### VPS with NER (same VPS, 2 parallel scans)

| Test | Requests/s | p50 | p90 | p99 | RAM peak |
| --- | --- | --- | --- | --- | --- |
| First scan (model load) / next scan, 2 KB | – | 6.2 s / 2.7 s | – | – | – |
| Load NER new text 1/s | 0.5 ok + 48 % 429 | 3.6 s | 3.9 s | 4.6 s | 691 MB |
| Load NER cached text 150/s | 150 | 6.8 ms | 56 ms | 297 ms | 502 MB |
| Stress NER new text, 1 / 2 clients | 0.3 / 0.4 | 3.9 / 4.8 s | 4.4 / 5.5 s | – | 552 / 715 MB |
| Stress gateway / regex scan, 256 clients (model loaded) | 551 / 801 | 419 / 250 ms | 750 / 599 ms | 1,020 / 907 ms | 517 MB |
| Soak 20 min, 61/s (gateway 50, usage 2, cached 10, new 0.5) | 61 | 9-21 ms | 33-266 ms | 0.2-1.3 s | 580-617 MB avg, 729 MB peak, flat |
| 5.5 min idle after (unload) | – | – | – | – | 153 MB |

- A new 2 KB scan takes about 3.6 s on this VPS (about 5 times the laptop), so it handles
  about 0.5 new scans per second. Faster requests wait for a slot (gateway) or get 429
  (scan preview). Cached texts stay in milliseconds.
- The peak was about 730 MB with 2 KB texts, under the 1 GB minimum in [Sizing](#sizing).
- The soak had 1 error in about 73,000 requests (a 401 during the client's re-login).

### macOS (native release build, 8 cores)

The same suite on macOS gave the same picture: no server errors, regex scans up to about
7,200 requests/s, a flat soak at about 690 MB with NER on. One difference: after the idle
unload macOS kept about 350 MB, because its allocator keeps freed memory in the process.
Linux (Docker, VPS) gives the memory back. Use the Linux numbers to size a server.

## Earlier measurements

These runs are from 2026-12-25 and 2026-12-26, before the NER batch dropped from 480 to
120 padded words. NER peaks are lower now; the rows without NER still hold.


### VPS (4 cores, 8 GB, Docker, `MALLOC_ARENA_MAX=2`)

Production build after the memory fixes. Load: waves of 5, 10 and 20 parallel coding-agent
requests (35 in total) through a real provider. All 35 succeeded in every run.

| State | Without NER | With NER |
| --- | --- | --- |
| Idle | 38 MB | about 600 MB while the model is loaded |
| Peak during the 35-request waves | 56 MB | 1,176 MB |
| 5 minutes after the last scan (idle unload) | – | 94 MB |

### Docker on a 4-core laptop (Linux image, glibc, `MALLOC_ARENA_MAX=2`)

Fresh data directory. Each row was measured once, so read them as rough values.

| State | Before the fix | Now |
| --- | --- | --- |
| Boot (first 55 s) | 13 MB | 13 MB |
| Pricing catalog sync, peak | 103 MB | 29 MB |
| After the pricing sync | 100 MB | 24-29 MB |
| Each dashboard login | +about 20 MB that stayed | flat (trimmed after the hash) |
| 3 bursts of 50 parallel requests of 100 KB-1 MB, then idle | 100-107 MB (glibc default arenas) | 51-53 MB |
| NER loaded, idle | 443 MB | 431 MB |
| NER, 10 parallel requests, peak | 795 MB | 764 MB |
| NER, 20 s after the burst | 489 MB | 460 MB |
| NER, after the idle unload | 245 MB (after 15 min) | 61 MB (after 5 min) |
| NER, 5 s after **Remove** | 366 MB | 73 MB |

NER rows use one blocked chat request of about 2 KB with a fake name and address per scan.

## Latency under load

| Case | Result | Setup |
| --- | --- | --- |
| Gateway overhead without NER | p50 2.6 ms, p99 6.3 ms at 150 requests/s; not visible next to provider time | [Load test results](#load-test-results), VPS waves |
| NER scan, 2 / 5 / 10 / 30 KB (one at a time) | 431 / 1,329 / 2,464 / 7,282 ms | macOS arm64 release |
| NER scan, 50-100 KB | about 10.5 s: the 10 s budget runs out and the scan falls back to regex (`nerPartial`) | macOS arm64 release |
| NER, first scan after an unload | about 1.1 s more (file hash check and model load) | Docker |
| NER, warm vs cold scan of 2 KB | 0.70-0.74 s vs 1.85-1.91 s | Docker |

At most 2 NER runs go at once (Memory setting, 1 or 2). Other chat requests wait for a free run (at most 30 s), so under a
burst the scan time adds up. The scan preview answers 429 instead of waiting. Full limits: [NER limits](ner.md#limits).

- Memory (Privacy page, Model settings) sets 1 or 2 parallel scans. Lower memory is 1, Faster is 2 (default). See [Stress](#stress) for the measured trade-off of 1 and 2.
- The model batch is 120 padded words (was 480). In Docker on Linux (4 cores), one 20 KB scan peaks at about 455 MB instead of 585 MB, and a burst of 10 x 20 KB at about 500 MB instead of 890 MB. Single-scan time is the same; a burst of short texts can take about 20 % longer.
- A request whose texts are all cached does not load the model, take a scan slot, or reset the idle timer.
- In `log_only`, the shadow check does not run the model again, so wall time for texts with names drops (20 KB with a name: 8158 ms before, 4342 ms after, native macOS).

## What uses RAM and why

- **glibc memory pools (arenas).** By default glibc keeps up to 8 pools per core. After a
  burst each pool holds on to freed memory, so RSS stays high. The image sets
  `MALLOC_ARENA_MAX=2`; see [Running with Docker: Memory](docker.md#memory).
- **Pricing catalog sync.** Once a day (by default) the server downloads the models.dev
  catalog (about 7.5 MB of JSON, 10,000+ models) and parses it. It parses straight into
  small structs and trims the heap after, so the peak is about 29 MB. See
  [Pricing sync](pricing-sync.md).
- **Argon2id password hashing.** Each dashboard login, password change or re-auth hashes
  with about 19 MiB. The server trims the heap after each hash.
- **Privacy catalog and tokenizer.** Regex rules and the token counter load once, on first
  use (estimated 10-30 MB).
- **NER model (optional).** The int8 GLiNER model and ONNX Runtime need about 430-490 MB
  loaded and up to about 250 MB more while scans run (2 at most; longer texts use more). The server unloads it after a quiet
  period and trims the heap.

"Trim" means `malloc_trim(0)`: glibc gives free pages back to the system. The server trims
after the pricing sync, after a password hash, when the last NER scan of a burst ends, after
an idle unload and after **Remove**. It runs only on Linux with glibc; on macOS it does
nothing.

## Settings that change RAM

| Setting | Default | Lower value | Higher value |
| --- | --- | --- | --- |
| `MALLOC_ARENA_MAX` (env, Linux) | `2` in the image | `1`: smallest RSS, more lock contention | `4`+: for many cores and very high concurrency, more RSS after bursts |
| **Idle unload** (settings JSON only, `privacyFirewall.ner.idleUnloadMinutes`) | 5 min | 1-3 min: RAM comes back sooner, more cold loads | 15-60 min: fewer cold loads on busy servers, about 430 MB+ held longer |
| Pricing sync interval (Settings, `pricingSyncIntervalHours`) | 24 h | 6-12 h: short peak more often | 168 h: fewer peaks; or turn auto-sync off |
| NER on or off (Privacy page) | off | off: no model, under 100 MB | on: plan for 1 GB+ |

The NER run limit is 1 or 2 (Privacy page, Model settings, Memory; default 2) and applies on Save. The
idle unload setting applies at the next 30 s check, without a restart.

## How to measure

### Full suite (smoke, load, stress, spike, soak)

`scripts/perf/suite.py` runs the tests in [Load test results](#load-test-results). It needs
Python 3 and `aiohttp` (`pip install aiohttp`). It sends no request to a provider, so it
costs nothing.

```sh
export ROUTRIX_PASSWORD=...   # dashboard password of the test server
scripts/perf/suite.py --base http://127.0.0.1:20127 --container routrix --ner --out results.json
```

- `--pid <pid>` or `--container <name>` adds RSS and CPU to each row. Without it you get
  latency only.
- `--ner` adds the NER steps. Install the NER files on the Privacy page first.
- `--tests smoke,load` picks tests; `--soak-minutes 30` makes the soak longer; `--quick`
  runs short steps (about 4 minutes) to check the setup.
- Each step prints one JSON line: requests/s, error %, 429 %, p50/p90/p95/p99/max in ms, and
  RSS/CPU average and peak. `--out` saves all rows.
- The suite turns the NER setting on and off as each step needs, and puts the old value
  back at the end. Run it against a test server, not one that serves real traffic.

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

   Add `--pii` to put a fake name and address in each prompt, so the privacy firewall and
   NER scan it. `--size-kb` sets the prompt size. Each wave prints one JSON line: status
   codes, average and max latency.

4. Read `rss.log` for the boot value, the peak and the value after the waves. For the NER
   unload, leave the server idle for the unload time plus 30 s and read it again.

Tips:

- Point the waves at a cheap model, or at a combo you made for testing. Every request goes
  to a real provider and costs money.
- Run each case a few times. One run can be off by 10-20 %.
- On macOS, RSS is lowered by memory compression. Use `footprint <pid>` or `vmmap` for the
  honest number. Trim does nothing there, so freed memory comes back more slowly.

## Troubleshooting high RAM

| What you see | Likely cause | What to do |
| --- | --- | --- |
| RSS stays at 500 MB+ and the NER model never unloads | A client sends a request with text in it at least once per idle window, so the model is never idle | Open **Usage**, look at request details for the last minutes, and find the client (API key, headers, user agent). Slow it down, fix it, or set that key's privacy mode to `off` ([per-key policy](privacy-firewall.md#per-key-policy); NER has no per-key switch) |
| RSS stays 50-100 MB above idle after a burst | glibc pools hold freed memory | Check that `MALLOC_ARENA_MAX=2` is set (the image does it; systemd needs it, see [Deploying: Memory](deployment.md#memory)) |
| RSS stays above the boot value after NER was used | glibc keeps pages the model released | **Settings -> Server -> Restart server**: same PID, RSS back to the boot value ([details](deployment.md#restart-from-the-dashboard)) |
| RSS jumps once a day | Pricing catalog sync | Normal: it goes back within seconds. Lower the interval or turn auto-sync off if you need flat RAM |
| Server killed during a burst (exit 137) | Container memory limit under the NER peak | Raise `mem_limit` to `1g` or more, set Memory to Lower memory, or turn NER off |
| RSS on macOS looks very different from Linux | Memory compression; no trim on macOS | Read `footprint`, not RSS |
| A scan returns `nerPartial` | Text too long for the 10 s budget, or the 2 runs are busy | Normal under load: the regex rules still ran. See [NER limits](ner.md#limits) |

One real case: a companion app on the same server retried a failed chat every minute. Each
retry sent about 20 KB of chat history, the NER scan took about 12 s, and the model never
unloaded (RSS stayed about 550 MB). Turning that app's retries off brought RSS down to
94 MB five minutes later.
