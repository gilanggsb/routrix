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
