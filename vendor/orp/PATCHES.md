# Patches to orp 1.0.0

This directory is `orp` 1.0.0 from crates.io (Apache-2.0, see `LICENSE.txt`) with the changes below.
The root `Cargo.toml` uses it through `[patch.crates-io] orp = { path = "vendor/orp" }`.
Changed code is marked `PATCH` in the source. `Cargo.toml` is the published one, unchanged.

Why: orp hides the ONNX Runtime session options that decide RAM use. We need them for the NER
memory work (see `.grimoire/plans/20261225-01-ner-optimization.md`).

## Changes

1. `src/params.rs`: `RuntimeParameters` gets three fields and builder and getter methods.
   - `prepacking: Option<bool>` (`with_prepacking`, `prepacking`). Default `None`, the ORT default.
   - `memory_pattern: Option<bool>` (`with_memory_pattern`, `memory_pattern`). Default `None`.
   - `arena_shrink: bool` (`with_arena_shrink`, `arena_shrink`). Default `false`.
2. `src/model.rs`:
   - New private fn `builder(params)`: `Session::builder()` plus `with_prepacking` and `with_memory_pattern`
     when set. Used by `Model::new` and `Model::new_from_bytes` instead of `Session::builder()`.
   - New private fn `run_options(params)`: when `arena_shrink` is on, `RunOptions` with the config entry
     `memory.enable_memory_arena_shrinkage = cpu:0`.
   - `Model` gets a `run_options` field. `Model::run` calls `run_with_options` when it is set.

With default parameters the behavior is the same as upstream 1.0.0.

## Dropping the patch

When upstream orp adds these options (or when we stop needing them):

1. Delete `vendor/orp/` and the `[patch.crates-io]` section in the root `Cargo.toml`.
2. Remove the `COPY vendor vendor` lines in the `Dockerfile`.
3. Adapt `crates/ner-engine/src/gliner.rs` to the upstream names (or drop the options).
4. Run `cargo update -p orp`, then `cargo deny check` and `cargo test -p ner-engine`.
