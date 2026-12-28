# Names and addresses (optional NER)

This is the guide for the optional NER model in the privacy firewall. NER finds person names and addresses that regex patterns miss. For the rest of the firewall, see [privacy-firewall.md](privacy-firewall.md). For developer notes (engine crate, golden test, benchmarks), see [crates/ner-engine/README.md](../crates/ner-engine/README.md).

Code: `apps/server/src/features/privacy/ner/` and `crates/ner-engine/`.

## What it does

- Adds the categories `person` and `address`. Placeholders are `<RTX_PERSON_n>` and `<RTX_ADDRESS_n>`.
- Off by default. The default action is `log_only` in every preset, including Recommended.
- It is a global setting. There is no per-key switch, but per-key category actions for `person` and `address` still apply.
- Model: `knowledgator/gliner-pii-base-v1.0` (int8, Apache-2.0), run through `gline-rs` and ONNX Runtime 1.20.1. Prompt text stays on the server.
- Platforms: macOS arm64, Linux x86_64, Linux aarch64. There is no musl build (the Docker runtime image is glibc). On other platforms the state is `unavailable`.
- Merge order: NER findings rank below catalog and custom rules, equal to the heuristic, and above the PII patterns.

Settings (inside `privacyFirewall`):

```json
{"ner": {"enabled": true, "thresholds": {"person": 0.5, "address": 0.3}}}
```

## When a scan runs

| Step | Value | Constant |
| --- | --- | --- |
| Text shorter than this is skipped | 4 characters | `MIN_TEXT_CHARS` (`ner/detector.rs`) |
| Chunk size | 60 words, split by sentence | `MAX_WORDS` (`ner/chunk.rs`) |
| Overlap between chunks | 8 words | `OVERLAP_WORDS` (`ner/chunk.rs`) |
| Words per model batch | 120 | `BATCH_WORD_BUDGET` (`ner/batch.rs`) |

Thresholds are one per label. `ner.thresholds.person` defaults to 0.5 and `ner.thresholds.address` to 0.3. The server accepts 0.1 to 1.0. The Privacy page sets them with Sensitivity presets (see [Privacy page controls](#privacy-page-controls)). Addresses need the lower default because Indonesian addresses score low.

Address cues: Indonesian address patterns (Jl., Jalan, Gg., RT/RW, Kel., Kec., Kab., Kota, 5-digit postal code) work as soon as `ner.enabled` is true, even before the model is downloaded. A span needs a strong cue, so "Kota Mekarjaya" alone is not an address.

Quality (T1 spike, a 60-line set written for the spike, may be overfit): F1 Indonesian 0.90 person and 0.75 address (0.84 with cues). English 0.96 and 0.92.

## Privacy page controls

The names and addresses row is in the What to look for card on the Policy tab.

- **Toggle:** turns NER on or off. It is a draft: press Save to keep it.
- **Model settings (gear):** holds two drafts, both kept by Save:
  - **Sensitivity:** Fewer false alarms, Balanced (default), or Catch more. Fewer false alarms raises both thresholds by 0.15. Catch more lowers both by 0.15. Values stay between 0.10 and 0.95. Balanced is the default (0.5 for persons, 0.3 for addresses). A saved value that matches no preset shows as Custom and is kept.
  - **Memory:** Faster (2 scans at a time, default) or Lower memory (1 scan at a time).
- **Download, cancel, and Remove model** act at once. They are not drafts.

Idle unload is no longer in the UI. The saved value (`privacyFirewall.ner.idleUnloadMinutes`, default 5 min) still applies. Change it in the settings JSON.

## Turn it on

1. In the Privacy page, an admin turns NER on.
2. The confirm dialog shows the download size. Routrix downloads the files once.
3. The status goes `downloading`, then `verifying`, then `ready`.

What is downloaded: the model (196,757,174 bytes), `tokenizer.json`, and the ONNX Runtime library for this platform. The dialog shows the exact size from the manifest (about 222 MB in the fallback text). About 240 MB is used on disk. Files live under `<data dir>/ner/files/`.

Safety checks (`ner/manifest.rs`):

- Every file has a pinned HTTPS URL, an exact size and a SHA-256. The model comes from a pinned Hugging Face revision (`HF_REVISION`).
- A wrong hash removes the file and marks the install `failed`. A file over the pinned size is cut off and fails the install.
- A redirect may only go to a listed host.
- Nothing outside the manifest is ever downloaded.

### Hosts Routrix connects to

| Host | Used for |
| --- | --- |
| `huggingface.co`, `hf.co` (a subdomain also passes, so the CDN works) | Model and tokenizer (`HF_HOSTS`) |
| `github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com` | ONNX Runtime release asset (`GITHUB_HOSTS`) |

Allow these hosts in a firewall or proxy that blocks outbound traffic.

### Timeouts and retries

| Item | Value | Constant |
| --- | --- | --- |
| Connection handshake timeout | 30 s | `HANDSHAKE_TIMEOUT` (`ner/download.rs`) |
| Idle timeout (no bytes received) | 30 s | `IDLE_TIMEOUT` (`ner/download.rs`) |
| Retries after the first try | 3, after 1 s, 4 s and 10 s | `BACKOFF` (`ner/retry.rs`) |

A network error, a 5xx reply, or a connection that ends early is retried. A retry resumes with an HTTP `Range` request after re-hashing the part already on disk. A server that does not answer `206` with a matching `Content-Range` gets a fresh download. A 4xx reply, a wrong hash, or a file over the pinned size is not retried. A server restart drops the partial file.

### Model states

| State | Meaning |
| --- | --- |
| `not_installed` | No model files. |
| `downloading` | Download runs. Has `bytes` and `total`. |
| `verifying` | Hash checks run. |
| `ready` | Installed and usable. |
| `update_available` | The installed files have another manifest version. NER does nothing until the admin accepts the confirm dialog again. |
| `failed` | The install failed. Has `reason`. |
| `unavailable` | No data dir, or no pinned runtime for this platform. Has `reason`. |

If the model fails to load, Routrix remembers it for 30 s (`RETRY_AFTER`, `ner/runtime.rs`). It does not hash 200 MB again on every request in that time. Scans use the regex fallback meanwhile.

### API

Dashboard session. Mutations need CSRF.

- `GET /api/privacy/ner`: status, one of the 7 states above.
- `POST /api/privacy/ner` with `{"confirm": true}`: starts the download and returns 202. It returns 409 if a download runs, the model is installed, or the state is `unavailable`. A body without `confirm: true` is rejected as invalid input.
- `DELETE /api/privacy/ner`: cancels a running download, or removes the installed files. The Remove model button on the Privacy page does the same.

## Performance and RAM

Plan for about 430 MB while the model is loaded.
The 1.2 GB peak at the 2-run cap was measured on a VPS with real traffic, before the smaller batch; expect up to about 0.8 GB now, so give the server 1 GB or more.
2 parallel scans (Memory: Faster, default) against 1 (Memory: Lower memory), measured in Docker on Linux with 4 cores and fresh 2 KB texts: about 15 % more scans per second (1.5 against 1.3), but the median scan takes about 1.3 s instead of 0.74 s and the peak is about 55 MB higher (about 655 MB against 600 MB). Pick 1 when latency or RAM matters more than throughput. Scan time
grows roughly linear with text size (about 1.3 s for 5 KB, 7.3 s for 30 KB on macOS arm64);
past about 50 KB the 10 s budget runs out and the scan falls back to regex. After an idle
unload the server trims the heap, and RSS goes back to about 60-95 MB on Linux. Measured
tables, sizing and how to measure: [Performance and RAM](performance.md).

The server returns freed heap to the system (`malloc_trim`) after an idle unload and when the last scan of a
burst ends. A cold load (file hash check and session build) adds about 1.1 s to the first scan after an unload. After a verified SHA-256, a reload of the same file (same size and mtime) skips the hash.

The batch budget is 120 padded words (it was 480). In Docker on Linux, peak RSS is about 130 MB lower for one 20 KB scan and about 390 MB lower in a burst of 10 x 20 KB (about 500 MB instead of 890 MB). Single-scan time stays the same; a burst of short texts can take about 20 % longer.

If RSS stays high after NER use, use **Settings -> Server -> Restart server**. See [Restart from the dashboard](deployment.md#restart-from-the-dashboard). A restart signs every dashboard session out.

### What NER skips

- **Cached texts.** If every text of a request is already in the scan cache, Routrix answers from the cache. It does not load the model, take a scan slot, or reset the idle timer. After an idle unload, such a request leaves the model out.
- **Second pass in `log_only`.** The shadow check runs the regex rules only. The model runs once per text. In `redact`, Routrix still rescans the redacted text with the model, so the model can run twice for a text with a name or address.

### Limits

| Limit | Value | Where |
| --- | --- | --- |
| Model runs at once | 1 or 2 (default 2), shared by gateway requests and Try it previews. Setting: Privacy page, Model settings, Memory (Faster = 2, Lower memory = 1), applied on Save | `NER_CONCURRENCY_LIMIT` (`ner/config.rs`) |
| Threads per run | cores / 2, clamped to 1..4 | `intra_threads` (`ner/config.rs`) |
| Inference budget per request | 10 s, shared by all chunks (model load not counted) | `INFERENCE_BUDGET` (`privacy/detector.rs`) |
| Wait for a free permit | at most 30 s | `PERMIT_WAIT_CAP` (`privacy/inference_gate.rs`) |
| Idle unload | 5 min without a scan and no run in flight (setting: 1, 3, 5, 15, 30 or 60 min) | `privacyFirewall.ner.idleUnloadMinutes` (settings JSON only; no Privacy page control) |
| Idle check interval | 30 s | `TICK` (`ner/idle.rs`) |

After an idle unload, the next scan loads the model again (about 1.1 s on Linux, outside the request deadline). A shorter idle time saves RAM; a longer one avoids that load on busy servers. A change applies at the next check, without a restart. A new model version frees the old one before it loads.

With Memory set to Lower memory (1 scan), a second scan waits for the slot (at most 30 s). The dashboard scan endpoint (`POST /api/privacy/scan`, used by the Try it drawer) returns `429 ner_busy` right away.

Engine tuning kept: graph optimization Level3 and embedded weights. Two experiments (external weights, other opt levels) were not adopted. See `.grimoire/plans/20261225-01-ner-optimization.md`, section "Follow-up experiments".

## When NER fails

On a timeout, a model load failure, a model error, or a permit wait over the cap, Routrix rescans the same text without the model. It uses regex detectors and address cues. Then:

- The result is never cached.
- The request detail gets `nerPartial: true`. The Usage table shows a "NER partial" badge.
- A daily counter in `privacyNerPartialDaily` (`day`, `apiKeyId`, `count`) counts it.

What happens next depends on the effective policy of the request (key override, `ruleActions`, category):

- **Best effort:** every NER rule id (`ner-person`, `ner-address`, `ner-address-cue`) resolves to `log_only` or off. The request continues with the regex result.
- **Strict:** a NER rule resolves to `redact` or `block`. `onGuardFailure` decides. `fail_closed` rejects the request (`privacy_internal_error`, `guardError` `scan/detector_failed`). `fail_open` sends the body already protected by the regex detectors, never the original. A regex `block` finding (for example a credential) still blocks in both cases.

The Try it drawer (preview) falls back like the gateway, but never silently. If the model fails or the 10 s budget runs out, it returns the regex result with `nerPartial: true`, and the dashboard shows "Names and addresses were not checked". Without a free permit it returns `429` with code `ner_busy` (nothing was checked; retry). Only if the regex scan fails too, it returns `502` with code `ner_failed`.

## Troubleshooting

| Symptom | Likely cause | What to do |
| --- | --- | --- |
| State `unavailable` | Unsupported platform, or no data dir | Use macOS arm64, Linux x86_64 or Linux aarch64 (glibc). Check the `reason` field |
| State `failed` after download | Network error, blocked host, or wrong hash | Read `reason`. Allow the hosts above. Press Remove model, then turn NER on again |
| Download stalls | No bytes for 30 s | Routrix retries 3 times. Check proxy and DNS |
| `POST` returns 409 | Download runs, model installed, or `unavailable` | Check `GET /api/privacy/ner` |
| State `update_available` | Routrix was upgraded with a new model manifest | Accept the confirm dialog again. NER does nothing until then |
| Many "NER partial" badges | Large texts hit the 10 s budget, or all permits are busy | Expect it for texts of about 50 KB and more. Regex still protects |
| Try it returns 429 `ner_busy` | Both permits are in use | Retry in a moment |
| Try it says names and addresses were not checked (`nerPartial`) | Model load error, or the text is too long for the 10 s budget | Check Console Log. Retry, or scan a shorter text. A failed load is remembered for 30 s |
| Try it returns 502 `ner_failed` | The scan failed even without the model | Check Console Log. Retry |
| High RAM after a burst | The model stays loaded until the idle time passes | Set `privacyFirewall.ner.idleUnloadMinutes` lower in the settings JSON (default 5 min). On macOS read the footprint, not RSS |
| Names or addresses missed | Threshold too high, or the model misses them | Choose Catch more under Sensitivity. Check that the action is not `log_only` if you expect redaction |

## Upgrading `gline-rs`, `ort` or the model

Only `crates/ner-engine` depends on `gline-rs` and `ort` (pinned `ort = "=2.0.0-rc.9"` by `gline-rs` 1.1.0). An upgrade touches that crate and `apps/server/src/features/privacy/ner/manifest.rs`:

1. Change the crate version, or the manifest entries (URL, revision, size, SHA-256; for ONNX Runtime also the SHA-256 of the extracted library per platform, and `ENGINE_API`).
2. Bump `VERSION` in the manifest (now `"1"`). Servers with an older copy show `update_available`.
3. Run the golden test with the real files (see [crates/ner-engine/README.md](../crates/ner-engine/README.md)): `ROUTRIX_NER_DIR=<dir> cargo test -p server golden -- --ignored --nocapture`. It must keep F1 per label within 0.05 of the T1 baseline. Dependabot (cargo, weekly) flags new `gline-rs` and `ort` releases.

`orp` is vendored in `vendor/orp/` (orp 1.0.0 plus session options for prepacking, memory pattern and arena shrink) and used through `[patch.crates-io]` in the root `Cargo.toml`, so Dependabot does not track it. When you upgrade `gline-rs`, check whether it needs a newer `orp`, then follow `vendor/orp/PATCHES.md` to port or drop the patch. The `Dockerfile` copies `vendor/` for this reason.
