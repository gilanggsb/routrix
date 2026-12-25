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
It reproduces the server chunking (60 words, 8 overlap) and batching (8 chunks per call) with
seeded Indonesian and English text that holds names and addresses. It needs the installed model
files and is not part of `make test-rust`.

```sh
cargo build --release -p ner-engine --example ner_bench
target/release/examples/ner_bench --data-dir .routrix/data/ner/files \
  --concurrency 4 --sizes 5 --requests 40 --idle-secs 0
```

Flags: `--data-dir` (model.onnx, tokenizer.json, libonnxruntime*), `--batch` (chunks per call, 8),
`--concurrency` (1), `--sizes` (KB list, `1,5,20,100`), `--requests` (per size, 20), `--idle-secs`
(wait after the last size, then print the RSS; 60, use 0 to skip). The thread count is fixed at 4
in `gliner.rs` and has no flag yet. Run one invocation per table row and never run two at once.
