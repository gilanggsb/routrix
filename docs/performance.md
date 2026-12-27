# Performance and RAM

This page tells you how much memory Routrix needs, why its RSS goes up and down, and how
to measure it yourself. The numbers come from measured runs on 2026-12-25 and 2026-12-26.
Each table names its setup.

## Sizing

Routrix spends most of its time waiting on providers, so CPU is rarely the limit. RAM
depends on one thing: whether the optional NER model ([Names and addresses](ner.md)) is on.

| Setup | Minimum RAM | Recommended | Docker `mem_limit` | CPU |
| --- | --- | --- | --- | --- |
| Without NER | 256 MB | 512 MB | `256m` or more | 1 core |
| With NER | 1.5 GB | 2 GB | `1536m` or more | 2 cores or more (a scan uses up to 4 threads) |

- Without NER the server idles at about 40 MB and stayed under 80 MB in every burst we ran.
- With NER a busy burst on the VPS peaked at about 1.2 GB, before the batch dropped to 120.
  In Docker on Linux the smaller batch cut a 10 x 20 KB burst peak from about 890 MB to 500 MB,
  so expect about 0.8 GB now. A limit under the peak can kill the server (OOM) during a burst,
  not when it is idle.
- Disk: about 240 MB more for the NER files under `<data dir>/ner/files/`.

## Measured RAM by state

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
| Gateway overhead without NER | not visible next to provider time | VPS waves above |
| NER scan, 2 / 5 / 10 / 30 KB (one at a time) | 431 / 1,329 / 2,464 / 7,282 ms | macOS arm64 release |
| NER scan, 50-100 KB | about 10.5 s: the 10 s budget runs out and the scan falls back to regex (`nerPartial`) | macOS arm64 release |
| NER, first scan after an unload | about 1.1 s more (file hash check and model load) | Docker |
| NER, warm vs cold scan of 2 KB | 0.74 s vs 1.91 s | Docker |

Only 2 NER runs go at once. Other requests wait for a free run (at most 30 s), so under a
burst the scan time adds up. Full limits: [NER limits](ner.md#limits).

- Parallel scans (Privacy page) can be 1 or 2. The default is 2. The effect of 1 on the peak is not measured.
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
- **NER model (optional).** The int8 GLiNER model and ONNX Runtime need about 430 MB loaded
  and about 150-300 MB more per running scan (2 at most). The server unloads it after a quiet
  period and trims the heap.

"Trim" means `malloc_trim(0)`: glibc gives free pages back to the system. The server trims
after the pricing sync, after a password hash, when the last NER scan of a burst ends, after
an idle unload and after **Remove**. It runs only on Linux with glibc; on macOS it does
nothing.

## Settings that change RAM

| Setting | Default | Lower value | Higher value |
| --- | --- | --- | --- |
| `MALLOC_ARENA_MAX` (env, Linux) | `2` in the image | `1`: smallest RSS, more lock contention | `4`+: for many cores and very high concurrency, more RSS after bursts |
| **Free RAM after idle** (Privacy page, `privacyFirewall.ner.idleUnloadMinutes`) | 5 min | 1-3 min: RAM comes back sooner, more cold loads | 15-60 min: fewer cold loads on busy servers, about 430 MB+ held longer |
| Pricing sync interval (Settings, `pricingSyncIntervalHours`) | 24 h | 6-12 h: short peak more often | 168 h: fewer peaks; or turn auto-sync off |
| NER on or off (Privacy page) | off | off: no model, under 80 MB | on: plan for 1.5 GB+ |

The NER run limit is 1 or 2 (Privacy page "Parallel scans", default 2) and applies live. The
idle unload setting applies at the next 30 s check, without a restart.

## How to measure

The scripts in `scripts/perf/` need only a shell and Python 3.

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
| Server killed during a burst (exit 137) | Container memory limit under the NER peak | Raise `mem_limit` to 1.5 GB+, or turn NER off |
| RSS on macOS looks very different from Linux | Memory compression; no trim on macOS | Read `footprint`, not RSS |
| A scan returns `nerPartial` | Text too long for the 10 s budget, or the 2 runs are busy | Normal under load: the regex rules still ran. See [NER limits](ner.md#limits) |

One real case: a companion app on the same server retried a failed chat every minute. Each
retry sent about 20 KB of chat history, the NER scan took about 12 s, and the model never
unloaded (RSS stayed about 550 MB). Turning that app's retries off brought RSS down to
94 MB five minutes later.
