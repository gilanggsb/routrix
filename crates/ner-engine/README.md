# ner-engine

The only crate that depends on `gline-rs` and `ort`. The server uses the `NerEngine` trait and
never names the library, so a move to a newer `ort`, `xberg-gliner` or a fork changes this crate
and the download manifest (`apps/server/src/features/privacy/ner/manifest.rs`) only.

## Upgrading

Change this crate and the manifest, bump the manifest `VERSION`, then run the golden test below.
Steps and platform facts are in [docs/ner.md](../../docs/ner.md#upgrading-gline-rs-ort-or-the-model).

## Offline builds

`gline-rs` depends on `ort` with its default features, and `ort-sys` then downloads an ONNX
Runtime archive at build time even with `load-dynamic` (and panics on targets without one,
such as musl). `.cargo/config.toml` sets `ORT_LIB_LOCATION` to `crates/ner-engine/ort-stub`,
which makes `ort-sys` skip the download. Nothing is linked from it: the runtime library is
loaded at run time, from the pinned and hash-checked file the model manager installs
(`<data dir>/ner/files/`). Anything that builds this workspace must keep `.cargo/config.toml`
(Docker `COPY` included) or set `ORT_LIB_LOCATION` itself. `cargo build --locked` then needs no
network beyond the crate registry.

## Golden test with the real model

Ignored by default. With the model, tokenizer and ONNX Runtime library in one directory:

```sh
ROUTRIX_NER_DIR=<dir> cargo test -p server golden -- --ignored --nocapture
```

It scores the T1 test sets (`.grimoire/spikes/phase5-t1/`) and fails when F1 per label drops
below the T1 baseline minus 0.05. Run it before and after any `gline-rs`, `ort` or ONNX Runtime bump.

## CI

CI never downloads ONNX Runtime or the model. The stub in `.cargo/config.toml` is enough for
`cargo build --locked` and `cargo test --workspace --locked` (the ubuntu runners have `g++`,
needed by `esaxx-rs`). The golden test stays manual because it needs the ~200 MB model and
the pinned ONNX Runtime library; run the command above on any Dependabot PR that bumps
`gline-rs` or `ort`.

## Benchmark

`examples/ner_bench` measures latency (p50, p95) and the RSS of the bench process in release mode.
It reproduces the server chunking (60 words, 8 overlap) and batching (8 chunks per call, or token-budget batches with `--word-budget`) with
seeded Indonesian and English text that holds names and addresses. It needs the installed model
files and is not part of `make test-rust`.

```sh
cargo build --release -p ner-engine --example ner_bench
target/release/examples/ner_bench --data-dir .routrix/data/ner/files \
  --concurrency 4 --sizes 5 --requests 40 --idle-secs 0
```

Flags: `--data-dir` (model.onnx, tokenizer.json, libonnxruntime*), `--batch` (chunks per call, 8), `--word-budget` (padded words per call, sorts chunks longest first; 0 = fixed batches),
`--threads` (4), `--no-prepack`, `--no-mem-pattern`, `--arena-shrink`,
`--concurrency` (1), `--sizes` (KB list, `1,5,20,100`), `--requests` (per size, 20), `--idle-secs`
(wait after the last size, then print the RSS; 60, use 0 to skip). The bench prints RSS and macOS
`phys_footprint`. Run one invocation per table row and never run two at once.

## Engine config

The server loads the engine with the balanced profile (`engine_config()` in
`apps/server/src/features/privacy/ner/runtime.rs`): memory pattern off, arena shrink after every
run, prepacking on (ONNX Runtime default), intra-op threads = cores / 2 clamped to 1..4
(`intra_threads()` in `ner/config.rs`; 2 is `NER_CONCURRENCY_LIMIT`). Chunks go to the engine in
token-budget batches of 480 padded words, longest first. User-facing behavior (limits, states,
failures, troubleshooting) lives in [`docs/ner.md`](../../docs/ner.md); this README does not repeat it.

## Memory and latency

Measured on macOS arm64 (8 cores), release build, only. Other platforms are not measured. Numbers
come from `.grimoire/plans/20261225-01-ner-optimization.md` (sections "Verify results" and
"Follow-up experiments"). Peak RSS is sampled every 50 ms and varies by a few hundred MB between
runs. "Footprint" is macOS `phys_footprint`.

| case (balanced profile) | before | after |
|---|---|---|
| model loaded, after warm-up | 789 MB | about 0.8 GB (footprint 424 MB after load, 608 MB after warm-up) |
| single request, 5 KB, p50 | 1328 ms | 1242 ms |
| single request, 20 KB, p50 | 5180 ms | 4814 ms |
| burst of 20 x 5 KB through the limit of 2, peak RSS | 3745 MB | 1294 MB (footprint 1140 MB), p50 3381 ms |
| server, 20 parallel x 3 KB, peak RSS (debug build before) | 2.5 GB | 1186 MB |
| RSS 60 s after the burst (bench) | 12 MB (macOS compression, not a real floor) | 1051 MB; the model stays loaded |
| server RSS 60 s after the burst | 1.37 GB (30 s) | 570 MB (617 MB at 30 s) |

Idle unload (default 5 min without a run, setting `privacyFirewall.ner.idleUnloadMinutes`) frees the model, and a heap trim follows (Docker: 245 MB -> 61 MB after unload); arena shrink alone did not
lower RSS on macOS. The per-variant table (batch budgets, memory pattern, prepacking, arena, threads)
is in the plan under O3. Prepacking off was rejected (+20 % latency at one request, limit 15 %).
Arena off is not used.

## Golden thresholds

The golden test scores with its own T1 thresholds, person 0.45 and address 0.15
(`apps/server/src/features/privacy/ner/tests/golden_tests.rs`). The product defaults are person 0.5
and address 0.3 (`ner/config.rs`). The code does not say why they differ. The F1 baselines and the
failure margin (baseline minus 0.05):

| set | person F1 | address F1 |
|---|---|---|
| ID | 0.90 | 0.75 |
| EN | 0.96 | 0.92 |

## Not adopted

External weights (about 180 MB less right after load, about 12 MB less after the first scan) and lower
graph optimization levels (7 to 16 % slower, lower accuracy; opt off fails the golden test) were
measured and not adopted. Details and the revisit condition are in the plan under "Follow-up
experiments".
