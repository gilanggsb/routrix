# T1 spike results: GLiNER via gline-rs for person/address NER

Date: 2026-12-24. Host: macOS arm64 (M-series, 8 CPU, 16 GB), Docker 29 (aarch64 Linux VM, 8 GB).
Toolchains: macOS rustc 1.99.1 (host default; repo CI uses 1.94), Docker rust:1.94-slim-bookworm and rust:1.94-alpine (rustc 1.94.1).
Crates: gline-rs 1.1.0, orp 1.0.0, ort =2.0.0-rc.9 / ort-sys =2.0.0-rc.9 (ONNX Runtime API 1.20), tokenizers 0.21.4.

## Summary

- **Stack works** on macOS arm64 and Linux glibc (aarch64), with both static ORT (A) and `load-dynamic` (B). A and B give the same spans (scores differ by at most 0.046 between the ORT 1.20.0 static and 1.20.1 dylib builds).
- **musl does not work in any variant** (details below). That is not a problem: **the Routrix server is already built for `*-linux-gnu`**. The Dockerfile only downloads the musl build of the `cargo-chef` tool. `cargo build` runs without `--target` in `rust:1-slim-bookworm`, so the image binary is glibc and dynamic (checked: `/app/server` in `routrix:local` is "dynamically linked, interpreter /lib/ld-linux-aarch64.so.1"). The release tarball is also gnu (ubuntu-latest). **No builder target change is needed.** The builder only needs `g++` (tokenizers builds `esaxx-rs` as C++). distroless `cc` already ships libstdc++.
- **Model: `knowledgator/gliner-pii-base-v1.0` (int8)** is the most robust choice. `onnx-community/gliner_multi_pii-v1` scores best on single short sentences, but its scores are compressed (it needs a 0.15 to 0.2 threshold), recall falls apart on multi-sentence text, and it needs about 1.3 GB RSS. `gliner-pii-small-v1.0` does not load in gline-rs 1.1.0 without a patch, and it is weak on Indonesian.
- **Indonesian addresses are weak for every model.** Recall is about 0.3 to 0.45 at sensible thresholds. Pair NER with regex cues (Jl./Jalan, Gg., RT/RW, Kel./Kec./Kab., 5-digit postal code).
- **Long text: gline-rs does not chunk.** `max_length` (default 512) counts *words* and silently truncates. Scores also fall as the input gets longer, and the int8 models suffer more than fp32. **Chunk small: sentence-based, ≤ ~60 words**, not 384 tokens.
- **Thread safety:** `GLiNER<SpanMode>` is `Send + Sync` (compile-time assert), and `inference(&self)`. One shared `Arc<GLiNER>` used from 4 threads works and scales almost linearly.

## Models

All ONNX files are from Hugging Face at the pinned revision. sha256 values were computed locally after download.

| | gliner-pii-small-v1.0 | **gliner-pii-base-v1.0** | gliner_multi_pii-v1 (onnx-community) |
|---|---|---|---|
| revision | d21aad5b4a7ec82b3d0970fd1ac74a12c087d85e | 5401231a6168725c3e8c7255a8992d6160db4f3d | 2e0397a7e8a250d76c37122232b3cbde42c8d629 |
| model file | onnx/model_quint8.onnx, 82,680,500 B | onnx/model_quint8.onnx, 196,757,174 B | onnx/model_int8.onnx, 349,120,924 B |
| model sha256 | 891589426ee96f2748b16439f44fad8c3f97e198e002a6637e58dee989500216 | 0514c8fd86d0513ce5351a3267f132b57d5bcd8f99a90d43cde1228092881d19 | 3efb3b91aef91ae11cd781126133063a33a2ffd7787ec73057bbd57a9781a7ab |
| tokenizer.json | 3,583,593 B, 84b3a9b18f04a0ccd03b72d9f871b7e0bec40fd7021ef50bc30a7c3693c11205 | 8,649,232 B, ee028763434d18611c1c36356ea1d050e90a9fa94ede57fac48b39f85f818ad1 | 16,331,948 B, 914bd3c8fb7b525af9e23b60d0ec7b1248ddb2b99014efd9c02ebeb022f8cab7 |
| license | Apache-2.0 (card) | Apache-2.0 (card) | No license in the onnx-community card; base model urchade/gliner_multi_pii-v1 is Apache-2.0 (languages en/fr/de/es/pt/it) |
| encoder / mode | ettin-encoder-68m, `token_level` | deberta-v3-small, `markerV0` (span) | mdeberta-v3-base, `markerV0` (span), max_len 384 |
| loads in gline-rs 1.1.0 | **no**: "unexpected logits shape" (the export emits [B,L,C,3]; gline-rs expects [3,B,L,C]). Works after a 3-line patch that permutes the axes (`gline-rs-patched/`) | yes | yes |
| load ms (mac, quiet) | 440–480 | 600–760 | 1,160–1,500 |
| peak RSS mac (short text / 370 words) | 285 / 323 MB | 688 / 927 MB | 1,242 / 1,336 MB |
| peak RSS Linux gnu (40-line eval / 148-word chunk) | – | 413 / 575 MB | – |
| ms per test line, median (ID / EN), 4 threads | 18 / 11 | 21 / 16 | 31 / 20 |
| ms per ~370-word chunk (≈490–610 subword tokens), 1 thr / 4 thr | 763 / 429 | 1,004 / 529 | 3,016 / 1,372 |
| ms per 148-word chunk, 4 thr (mac / Linux) | 103 / – | 204 / 296 | 405 / – |
| ms per 74-word chunk, 4 thr | 44 | 63 | 161 |
| best labels | L3: person, address, street address, full address | L4: "person name", "full address" | L5: person, name, address, location address, street address |
| best thresholds (person / address) | 0.4 / 0.2 | 0.45 / 0.15 | 0.2 / 0.15 |
| ID person P/R/F1 | 0.35 / 0.70 / 0.47 | 0.85 / 0.96 / **0.90** | 1.00 / 0.96 / **0.98** |
| ID address P/R/F1 | 0.80 / 0.18 / 0.30 | 0.69 / 0.82 / 0.75 | 0.85 / 0.82 / 0.83 |
| EN person P/R/F1 | 1.00 / 0.85 / 0.92 | 1.00 / 0.92 / 0.96 | 1.00 / 1.00 / 1.00 |
| EN address P/R/F1 | 0.95 / 0.50 / 0.65 | 0.86 / 1.00 / 0.92 | 0.75 / 1.00 / 0.86 |
| at a single threshold 0.5 (L1 or L4) | – | ID person 0.80, ID address 0.31, EN 0.96 / 1.00 | ID person 0.36, ID address 0.00, EN 0.27 / 0.29 |

Timing caveat: the host was shared with other heavy builds (load average 25–34 late in the run). The numbers above are from the quieter early runs. A later re-run under load was 2–4x slower (`out/latency-mac.txt`). All numbers are aarch64. The amd64 release target was not measured.

### Length effect (Indonesian lines joined into longer docs; labels L5)

Recall per doc length (P/R person, P/R address):

| doc length | base int8 @0.2 | base int8 @0.3 | base **fp32** @0.3 | multi int8 @0.2 |
|---|---|---|---|---|
| 1 line (~15 words) | 0.23/1.00, 0.71/0.82 | 0.39/0.96, 1.00/0.36 | 0.49/1.00, 0.60/0.55 | 1.00/0.96, 0.81/0.55 |
| ~60 words | 0.70/0.91, 0.71/0.45 | 0.86/0.83, 1.00/0.36 | 0.88/0.91, 0.60/0.27 | 1.00/**0.26**, 0.92/0.45 |
| ~120 words | 0.80/0.91, 0.79/0.45 | 0.89/0.74, 1.00/0.27 | 1.00/0.91, 0.71/0.27 | 1.00/0.52, 1.00/0.18 |
| ~250 words | 0.82/0.83, 0.82/0.45 | 1.00/0.30, 1.00/0.09 | 1.00/0.83, 1.00/0.18 | 1.00/0.30, 1.00/0.18 |

At 0.5, base int8 person recall drops to 0.17 at 60 words and to 0 at 250 words. Longer input in one pass pushes all scores down. Quantization makes this worse: fp32 base holds up better, but its file is 665 MB (sha256 c6ccec44625d46bfe3191152e41d6564b69bc9d4313b7f3e419e8372679e9fed).

Long-text check (1,101 words, entities at the start and the end): with `max_length=512` only the first name is found, because the rest is truncated silently. With `max_length=None` the whole text runs in one pass (3.6 s), and the entities at the end are still missed.

## Build matrix

| target | link mode | builds? | runs? | binary size (stripped) |
|---|---|---|---|---|
| macOS arm64 | A: download-binaries, static ORT | yes (16 s warm) | yes | 16.9 MB |
| macOS arm64 | B: load-dynamic | yes | yes, via `ort::init_from(path).commit()` or `ORT_DYLIB_PATH` | 4.1 MB + libonnxruntime.1.20.1.dylib 25.5 MB (official osx-arm64 tgz 7,878,242 B, sha256 b678fc3c2354c771fea4fba420edeccfba205140088334df801e7fc40e83a57a) |
| Linux aarch64 gnu (bookworm, glibc 2.36) | A | yes (103 s cold) | yes | 21.5 MB, links libstdc++, libgcc_s, libm, libc |
| Linux aarch64 gnu | B | yes (91 s cold) | yes, same spans as A | 4.5 MB + libonnxruntime.so.1.20.1 (official linux-aarch64 tgz 5,366,376 B, sha256 ae4fedbdc8c18d688c01306b4b50c63de3445cdf2dbd720e01a2fa3810b8106a) |
| Linux aarch64 musl (alpine) | A | **no**: `ort-sys` panics with "downloaded binaries not available for target aarch64-unknown-linux-musl". dist.txt has no musl entry for any arch | – | – |
| musl, static | B | yes, but only with `ORT_LIB_LOCATION=<anything>`. Without it ort-sys still tries to download and panics, because gline-rs keeps ort's default features | **no**: dlopen fails with "Dynamic loading not supported" (static musl) | 4.2 MB |
| musl, dynamic (`-C target-feature=-crt-static`) | B | yes | **no**: the glibc .so needs `ld-linux-aarch64.so.1`. With `gcompat`: "__getauxval: symbol not found" | – |

The only path to musl is building ONNX Runtime from source for musl. It is not worth it, because Routrix is already gnu.

Exact build commands: A is `cargo build --release`. B is `cargo build --release --features dyn`, where `dyn = ["gline-rs/load-dynamic", "ort/load-dynamic"]`. Docker runs: `docker/gnu.sh` and `docker/musl.sh`, with logs in `docker/*.log`.

Which ort features gline-rs forwards: `load-dynamic` plus every execution provider (`cuda`, `coreml`, `directml`, `tensorrt`, `openvino`, `xnnpack`, ...). There is no way to turn off ort's default `download-binaries`, because gline-rs depends on `ort` with default features. So a load-dynamic build still downloads the ~20 MB static ORT from parcel.pyke.io at build time (it does not link it), unless `ORT_LIB_LOCATION` is set. On macOS the build script's own download hung for more than 15 min. I worked around it by pre-filling `~/Library/Caches/ort.pyke.io/dfbin/<target>/<hash>/onnxruntime`.

## Thread safety

- `Session` has `unsafe impl Send/Sync` in ort rc.9, so `GLiNER<SpanMode>` is `Send + Sync`. `inference` takes `&self`.
- Test with one `Arc<GLiNER>` and `intra_threads=1`: 1 thread × 10 calls took 486 ms, 4 threads × 10 calls took 504 ms, and 8 threads × 10 calls took 1,478 ms (8 threads compete with E-cores and other load). All results were correct.
- Default threads: orp `RuntimeParameters::default()` uses 4 intra-op threads. Going past 4 made things slower on this host.

## Recommendation

- **Model:** `knowledgator/gliner-pii-base-v1.0`, `onnx/model_quint8.onnx` plus `tokenizer.json` at rev `5401231a…`. Pin both sha256 values above. About 205 MB to download. RAM: plan for about 0.6 GB on Linux and up to 0.9 GB on macOS. Labels: `"person name"`, `"full address"` (L4). Map them to `person` / `address`.
- **Link mode:** `load-dynamic` (feature `gline-rs/load-dynamic` + `ort/load-dynamic`). The binary grows by about 0.3–0.5 MB instead of 12–17 MB. Download ONNX Runtime **1.20.1** per platform with the model, using a pinned sha256 (official GitHub release tgz, `lib/libonnxruntime.so.1.20.1`; linux-x64 for the amd64 release, size and hash still to be recorded in T4). Set `ORT_LIB_LOCATION` in the build (Docker, CI) so ort-sys does not download at build time. Always call `ort::init_from(<absolute pinned path>).commit()` before the first GLiNER. Never rely on the default `libonnxruntime.so` lookup (it searches the exe dir and the system path).
- **Docker builder:** keep `rust:1-slim-bookworm` (gnu) and distroless `cc`. Add `g++` to the builder apt install. No musl.
- **Thresholds:** per label, not one global value. Defaults: person 0.5, address 0.3. Optionally let admins lower address. If the plan keeps a single global setting, 0.5 works for English and for Indonesian names, but Indonesian address recall is only about 0.3 at that value.
- **Chunking:** split on sentences or lines into chunks of ≤ ~60 words (hard cap 64 words, with an overlap of about 8 words when a sentence is longer). Do not use 384-token chunks. Batch several chunks into one `inference` call. Cost is about 60 ms per 60-word chunk (4 threads, aarch64), so a 2,000-word prompt takes about 2 s. Keep the time budget, scan only new user content, and cache.
- **Address:** add regex cues for Indonesian addresses (Jl./Jalan/Gg./Komplek/Perumahan, RT xx/RW yy, Kel./Kec./Kab./Desa, 5-digit postal code). NER alone misses most of them.
- **False positives to filter (base, Indonesian):** single-token, sentence-initial words such as "Tolong", "Cuaca", "Saya", "Halo" (0.3–0.6), product names (Gojek, Grab, Shopee at about 0.35–0.43) and code identifiers (`userName`). Drop single-token person spans that are in a small Indonesian stopword list, or that are code-like (camelCase, inside backticks).

## Open risks

1. **Missing or broken runtime lib panics** (ort rc.9 `lib.rs:109` uses `panic!`, not `Err`). Check the file and dlopen it first (libloading, `OrtGetApiBase` symbol), wrap model load in `catch_unwind`, and treat a failure as an NER install error. The lib path is a process-wide `OnceLock`, so changing it needs a restart.
2. **ort `=2.0.0-rc.9` is pinned by gline-rs** (old release candidate; latest is rc.15). The runtime lib must provide ORT API 20 (1.20.x). Newer ORT versions should accept it but were not tested.
3. **Dependency weight and cargo-deny:** tokenizers default features plus `http` pull in hf-hub, ureq, rustls/ring, indicatif, onig_sys (C) and esaxx-rs (C++), and the server never uses the network parts. Builds need a C++ compiler. Licenses look fine (Apache-2.0, MIT). Run `cargo deny` in T7.
4. **Score decay with input length** (int8 more than fp32) means detection quality depends on chunk size. A test should lock the chunker.
5. **Small, self-written test set** (40 ID + 20 EN lines). The thresholds may be overfit. Re-check with real (anonymised) prompts before raising defaults.
6. **amd64 not measured.** Timings and RSS are aarch64 only, and the host was noisy. CI should run one ignored real-model test on amd64.
7. **RSS is 3–4x the model file size** (orp hard-codes `GraphOptimizationLevel::Level3`. A custom `Session` setup could lower it but was not tested). Multi-thread use adds per-run memory.
8. **HF downloads were flaky** (curl errors 92/18, truncated `tokenizer.json`). T4 needs resume/retry, a size check and a hash check (already in the plan).
9. **Small model** would need a gline-rs fork or patch (token-level layout). It is not recommended anyway.

## Files

- `ner-bench/` bench source (Cargo.toml, src/main.rs). Subcommands: `eval`, `chunk`, `long`, `mt`, `inspect`.
- `gline-rs-patched/` gline-rs 1.1.0 with the token-mode axis patch (used through `[patch.crates-io]`).
- `testset-id.jsonl` (40 lines, 14 negatives), `testset-en.jsonl` (20 lines, 7 negatives). All names and addresses are fictional or generic.
- `scripts/` make_sets.py, score.py (a gold span is found when same-label predictions cover ≥ 50% of it; a prediction is a TP when it overlaps a same-label gold span by ≥ 50% of either span), sweep.py, grid.py, concat.py.
- `docker/` gnu.sh, musl.sh, gnu.log, musl.log.
- `out/` raw predictions, sweep and grid results, latency.
- Removed: models, target dirs, ORT archives, Docker images (rust:1.94-slim-bookworm, rust:1.94-alpine) and the cargo volume. A partial pull of rust:1.94-bookworm was cancelled. It may have left dangling layers, which I did not prune, to avoid touching other images.
