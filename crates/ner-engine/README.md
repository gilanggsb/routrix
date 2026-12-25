# ner-engine

The only crate that depends on `gline-rs` and `ort`. The server uses the `NerEngine` trait and
never names the library, so a move to a newer `ort`, `xberg-gliner` or a fork changes this crate
and the download manifest (`apps/server/src/features/privacy/ner/manifest.rs`) only.

## Upgrading

Change this crate and the manifest, bump the manifest `VERSION`, then run the golden test below.
Steps and platform facts are in `docs/privacy-firewall.md` (section "Names and addresses").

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

## Memory settings (O3, balanced profile)

The server uses: intra threads = cores / 2 (clamped 1 to 4), memory pattern off, arena shrink per run,
prepacking on, token-budget batches of 480 padded words. Median of 2 runs, release, 8-core arm64 Mac
(c1 = concurrency 1, 10 requests each, peak RSS varies by a few hundred MB):

| variant | c1 5 KB p50 / p95 | c2 5 KB p50 | c1 20 KB p50 | peak RSS c1 5 KB (footprint) | peak RSS c2 5 KB | after load |
|---|---|---|---|---|---|---|
| baseline (fixed 8, 4 threads) | 1328 / 1987 ms | 2378 ms | 5180 ms | 1190 (1054) MB | 1368 MB | 780 MB |
| budget 480 | 1267 / 1446 ms | 2308 ms | 4952 ms | 1342 (1190) MB | 1349 MB | 778 MB |
| budget 240 | 1166 / 1330 ms | 2306 ms | 4740 ms | 882 (728) MB | 1012 MB | 680 MB |
| budget 960 | 1420 / 1570 ms | 2622 ms | 5450 ms | 1332 (1179) MB | 1928 MB | 1072 MB |
| memory pattern off | 1335 / 1444 ms | 2446 ms | 5244 ms | 822 (668) MB | 1022 MB | 772 MB |
| prepacking off | 1600 / 2178 ms | 2652 ms | 5740 ms | 1146 (1000) MB | 1229 MB | 754 MB |
| arena shrink | 1304 / 1425 ms | 2362 ms | 5195 ms | 1252 (1099) MB | 1710 MB | 758 MB |
| 2 threads | 1572 / 1704 ms | 2766 ms | 6204 ms | 1234 (1080) MB | 1338 MB | 784 MB |
| **balanced** (budget 480 + mem pattern off + arena shrink) | 1242 / 1434 ms | 2297 ms | 4814 ms | 813 (660) MB | 1203 MB | 848 MB |
| balanced + prepacking off | 1362 / 1494 ms | 2499 ms | 5365 ms | 1002 (836) MB | 1174 MB | 894 MB |

Median of 2 runs per row (10 requests each; c1 = concurrency 1, c2 = concurrency 2). Peak RSS is sampled
every 50 ms and varies by a few hundred MB between runs, so differences under about 300 MB are noise. "Footprint"
is macOS `phys_footprint` (counts compressed pages, closer to Activity Monitor). 60 s idle of the balanced
profile at c2: peak 1174 MB, still 1174 MB after idle (footprint 1023 MB); no unload yet (O6), and no
compression drop in this run.

Prepacking off was rejected (+20 % latency at c1, limit 15 %). Arena off is not used. The full write-up
is in `.grimoire/plans/20261225-01-ner-optimization.md` under O3.
