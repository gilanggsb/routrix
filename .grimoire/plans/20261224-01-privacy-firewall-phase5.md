<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Privacy firewall phase 5: optional NER (names, addresses), loose placeholder matching, noisy-rule shortcut

_Run or resume: read `references/plan-execute.md`._

**Goal:** Roadmap row 5 of `docs/privacy-firewall.md` (:558). Add an optional NER detector (GLiNER through `gline-rs` + ONNX Runtime) that finds person names and addresses. The model is not bundled: the admin turns NER on in the Privacy page, sees a confirm dialog with the download size, and Routrix downloads it once (progress, SHA-256 check). Also: loose placeholder matching on restore, and a shortcut from Findings to quiet a noisy rule.
**Branch:** feat/privacy-firewall-phase5, from an up-to-date `development` (after PR #34)
**Commits:** one per task (`T<n>: <summary>`), no push
**Approach:** Spike first (T1). It proves the stack builds and runs on our targets and picks the model with an Indonesian test set. **Stop after T1 and show the results before T2.** Then a behavior-preserving `Detector` refactor, categories, the model manager, the NER detector, UI, build/CI, loose matching, shortcut, docs. Grimoire code-rules: files ≤ ~300 lines, functions ≤ ~50, UI logic outside components. Do not grow files already over ~300 (main.rs, shared/http/state.rs, usage/*, bootstrap.rs, keys/repo.rs); add new modules instead.

**Findings from research (2026-12-24):**
- `gline-rs` 1.1.0 (Apache-2.0): sync API, needs `tokenizer.json` + `model.onnx`, max 384 tokens per pass. Pins `ort = "=2.0.0-rc.9"` exactly.
- `ort` default `download-binaries` links a prebuilt ONNX Runtime at build time; no prebuilt for musl. `load-dynamic` loads the library at runtime instead.
- Our Docker builder targets musl (static); the runtime image (distroless `cc`) is glibc. Release Docker is amd64 only.
- Candidate models (Apache-2.0, ONNX int8): `knowledgator/gliner-pii-small-v1.0` ~83 MB, `-base-v1.0` ~197 MB, `onnx-community/gliner_multi_pii-v1` ~349 MB ("6 languages"). None states Indonesian support: must be tested.
- No download code in the server; `OutboundClient` buffers whole bodies. `ring` SHA-256 is already a dependency. Data dir lives on `Database.data_dir` only.
- No `Detector` trait in code; sources are summed in `RuleSet::scan_text_uncached` (rules.rs:106). Scan runs inline ≤256 KB, else `spawn_blocking`.

**Assumptions (change at approval if needed):**
- NER is off by default and global only (no per-key NER toggle in this phase; the per-key category actions for `person`/`address` still apply).
- New categories `person` and `address`, default action `log_only` in every preset, including Recommended. Placeholders `<RTX_PERSON_1>`, `<RTX_ADDRESS_1>`. They never fire unless NER is installed and on.
- The model is downloaded from Hugging Face at a pinned revision with a pinned SHA-256 per file in the source. A wrong hash deletes the file and marks the install failed. No other URL is accepted (no user-supplied URL in this phase).
- The confirm dialog shows: model name, download size, disk size, expected RAM (from T1), that text stays local, and the license. Download runs in the background; the page shows progress and can cancel. A remove button deletes the files.
- ONNX Runtime is linked with `load-dynamic` if T1 proves it works with `gline-rs`, so the default binary stays small and the runtime library is downloaded with the model (pinned hash, per platform). If not, NER ships behind a Cargo feature `ner` in a separate build (decided after T1).
- NER runs in `spawn_blocking` with a per-request time budget. A timeout or model error is a guard failure and follows `onGuardFailure`. Long text is chunked (384 tokens, 64 overlap).
- NER findings take part in the existing merge: priority below catalog/custom, above PII regex; a score threshold (default 0.5) is a global setting.
- Loose matching restores `<rtx_email_1>`, `RTX_EMAIL_1` (no brackets) and `< RTX_EMAIL_1 >` only when the exact id exists in this request's map. Non-stream and stream.
- "Noisy-rule tuning" = a Findings shortcut (set a rule to log only, or disable it) plus doc guidance; no automatic tuning (no real usage data yet).
**Out of scope:** Presidio sidecar adapter, a user-supplied model URL, GPU, per-key NER toggle, arm64 Docker, translated placeholders.
**Security:**
- Model and runtime downloads: HTTPS only, pinned URL + revision + SHA-256, written to a temp file in the data dir and renamed after the hash matches; size cap per file; no redirects to other hosts.
- Loading a native library is code execution: only the pinned, hash-checked file is loaded, from the data dir, never from a user path.
- NER sees prompt text in memory only; findings store ids, categories, ranges, never values (same as today).
- Loose matching only restores ids already in the map, so a model cannot inject other values.
**Created:** 2026-12-24 (WIB)
**Updated:** 2026-12-31 (WIB) — status synced to `done` (T1–T10 complete); NER portions were later removed by `20261230-01-remove-ner.md` (PR #54, `9c2d430`)

## Upgrade design (decided 2026-12-24)

`gline-rs` pins `ort = "=2.0.0-rc.9"`; newer paths (gline-rs PR to rc.12/13, `xberg-gliner` on rc.15, own fork) are not ready. Keep the pin, but make the upgrade cheap:
1. **One crate owns the library:** `crates/ner-engine` (workspace member) with our own trait `NerEngine` (`load(&EnginePaths) -> Result<Self>`, `infer(&[&str], &LabelSet) -> Result<Vec<Vec<Span>>>`). Only this crate depends on `gline-rs`/`ort`. Chunking, per-label thresholds, address cues, the detector, cache and UI live in the server and never name the library. Swapping to rc.15, `xberg-gliner` or a fork changes only this crate.
2. **Versioned manifest:** one file lists model, tokenizer and the ONNX Runtime library per platform (URL, revision, size, sha256) plus `engine_api` (the ORT API version the crate needs). With `load-dynamic`, ORT is not compiled in, so an ORT upgrade = crate bump + manifest entries.
3. **Update flow:** the server stores the installed manifest version. A mismatch after an upgrade shows "Update available" in the UI with the same confirm dialog; until then NER is a no-op (never a crash).
4. **Golden test:** the T1 test sets become a regression test with the real model (ignored by default, run in a CI job when the model cache is present). An upgrade must keep F1 per label at or above the recorded baseline. All other tests use a stub engine.
5. **Guards:** check files before load, `catch_unwind` around load and inference, a time budget, and Dependabot (cargo) to flag new `gline-rs`/`ort` releases.

## Tasks

### [x] T1. Spike: build, run and pick the model (no production code)

- Waits on: none · CODER: native
- Files: a throwaway crate under the scratchpad (not committed); results written into this plan under "T1 results"
- Do: build `gline-rs` with `ort` `load-dynamic` and with `download-binaries` on macOS arm64 and in a glibc Linux container; check if a musl static binary can load the runtime. Run the 3 candidate models on an Indonesian test set (about 40 sentences: names, addresses, plus negatives like product names and code) and an English set. Measure precision/recall per label, peak RAM, and latency per 384-token chunk.
- Result: a table, the chosen model, the link mode, and whether the Docker builder must move to glibc (`x86_64-unknown-linux-gnu`). **Stop and ask before T2.**

### [x] T2. `Detector` trait (behavior-preserving)

- Waits on: T1 · CODER: native
- Files: features/privacy/detector.rs (new), rules.rs (scan_text_uncached iterates detectors), pii.rs, heuristic, catalog, custom_rules adapters
- Behavior: no change in findings, order, or merge. Each source reports its priority and a cache-version part.
- Test: existing privacy tests unchanged and green; a test that the detector list matches the old sources.
- Verify: `make test-rust` -> pass

### [x] T3. Categories `person` and `address`

- Waits on: T2 · CODER: native
- Files: privacy/types.rs, policy/mod.rs (ALL_CATEGORIES, presets), policy/parse.rs, custom_rules/parse.rs, redact/builder.rs, frontend privacy-types.ts, privacy-config.ts, privacy-finding-label.ts, PrivacyCategoryGrid.svelte, tests
- Behavior: new categories default `log_only`; placeholders `RTX_PERSON`, `RTX_ADDRESS`; per-key override accepts them; imports of older bundles still work; the category grid shows them with a "needs NER" note while NER is not installed.
- Verify: `make test-rust`, `npm run check`, `npm run test:unit` -> pass

### [x] T4. Model manager: download, verify, status

- Waits on: T1 · CODER: native
- Files: features/privacy/ner/{mod,manifest,download,store}.rs (new; manifest is versioned per "Upgrade design" 2, store keeps the installed version for 3), a streaming HTTPS download helper (new, not in OutboundClient), state wiring for the data dir (small hook), api handlers `GET/POST/DELETE /api/privacy/ner` (new file), api tests (new)
- Behavior: states `not_installed | downloading{bytes,total} | verifying | ready | failed{reason}`; POST needs `{"confirm": true}`; cancel; delete; restart resumes as `not_installed` if files are partial; hash mismatch -> failed and file removed.
- Test: local test server serves a fake model: ok path, wrong hash, too large, cancel, redirect to another host refused.
- Verify: `cargo test -p server ner` -> pass

### [x] T5. NER detector in the scan

- Waits on: T2, T3, T4 · CODER: native
- Files: crates/ner-engine (new workspace crate, the only one that depends on gline-rs/ort, per "Upgrade design" 1 and 5), privacy/ner/{detector,chunk,labels,address_cues}.rs (new), detector registration, privacy settings `ner: {enabled, threshold}` (policy parse + validate), cache key includes NER state
- From T4: the extracted ORT library is not re-hashed after extraction; record its sha256 per platform in the manifest and check it before `init_from`, inside `catch_unwind`. Archive sha256 pins were verified independently against the official v1.20.1 assets (2026-12-24). No download resume/retry yet.
- From T2: `Detector::scan` returns `Vec<TextHit>` with no error path; add a fallible route for NER (timeout/model error -> guard failure). `version_part` is folded once when the RuleSet is built, so rebuild the RuleSet when NER config or the installed model version changes.
- Behavior: when enabled and ready, runs in `spawn_blocking` with a time budget; chunking with overlap and span dedupe; labels mapped to `person`/`address`; timeout/error -> guard failure path. Disabled or not ready -> no-op.
- Test: with a stub detector (trait) for unit tests; one ignored test that runs the real model if present.
- Verify: `make test-rust` -> pass

### [x] T6. Privacy page: NER section and confirm dialog

- Waits on: T4, T5 · CODER: native
- Files: features/privacy/ui/NerSection.svelte (new), logic/ner-state.svelte.ts (new), services api, reuse ModalDialog pattern from PrivacyModeChangeDialog, Playwright test (new)
- Behavior: status card; "Enable name and address detection" opens the confirm dialog (size, RAM, local only, license); progress bar with cancel; ready state with per-label thresholds (0.10–0.95, matching the backend) and remove; errors shown in plain words.
- From T5: Indonesian address cues run whenever `ner.enabled` is true, even before the model is installed; say so in the UI copy. Thresholds are per label (`ner.thresholds.person`, `.address`).
- Verify: `npm run check`, unit, Playwright privacy specs -> pass

### [x] T7. Build, Docker and CI

- Waits on: T1, T5 · CODER: native
- Files: Cargo.toml (workspace member ner-engine), Dockerfile (add g++, no ORT download at build), .github/dependabot.yml (cargo), CI job for the golden test, .github/workflows/ci.yml, release.yml, deny.toml if needed
- Behavior: default build and Docker image still build with `--locked`, `cargo deny` passes, image size change noted; CI builds and tests the NER path.
- From T5: `.cargo/config.toml` sets `ORT_LIB_LOCATION` to `crates/ner-engine/ort-stub` so ort-sys never downloads ORT at build time. The Dockerfile copies only `apps/server`, so the Docker build is broken until it also copies `.cargo/` and `crates/`. CI behavior of the stub is not tested yet. Golden baseline (real model, 2026-12-24): ID person 0.90, address 0.75 (0.84 with cues); EN 0.96 / 0.92.
- Verify: `cargo build --locked`, `cargo deny check`, `docker build` -> ok
- T7 notes: Dockerfile copies `.cargo/` and `crates/` in planner and server stages and installs `g++`; runtime stays distroless `cc`. Image (aarch64) 46.1 MB -> 56.2 MB, starts and serves `/`. CI/release need no change (ubuntu has g++, stub avoids the ORT download). Dependabot cargo weekly added. Golden test stays manual (see crates/ner-engine/README.md).

### [x] T8. Loose placeholder matching

- Waits on: T3 · CODER: native
- Files: redact/map.rs (regex + lookup), stream_restore/hold.rs (hold trigger without `<`), restore.rs, tests (new file)
- Behavior: restores lowercase, bracket-less and spaced variants only for ids in the map; stream hold works when the placeholder starts without `<`; hold limit kept bounded.
- Test: round trips in stream and non-stream for each variant; a near-miss id not in the map stays as is.
- Verify: `make test-rust` -> pass

### [x] T9. Findings shortcut for noisy rules

- Waits on: none · CODER: native
- Files: features/privacy/ui findings top-rules table (action menu), logic helper (new), unit test
- Behavior: per rule "Set to log only" or "Disable" adds a `ruleActions`/`disabledRules` entry through the normal save flow with confirm; credential rules show no action.
- Verify: `npm run check`, unit -> pass

### [x] T10. Docs and close-out

- Waits on: all · CODER: native
- Files: docs/privacy-firewall.md (row 5 done, NER section, ops: RAM, disk, removing the model), .grimoire/progress.md, this plan Results
- Verify: full `make test-rust`, `make test-e2e`, frontend check/unit/build, cargo deny -> pass
- T10 notes: docs only. `docs/privacy-firewall.md` has the new sections "Loose placeholder matching" and "Names and addresses (optional NER)" (with the upgrade steps), the noisy-rule shortcut paragraph, roadmap row 5 done and the open items. `crates/ner-engine/README.md` points to them. README and CHANGELOG are untouched (no CHANGELOG exists, README has no privacy section).

## Close-out (status: phase 5 done, T1-T10)

Open items:
1. The amd64 image size was not measured (aarch64: 46.1 MB to 56.2 MB).
2. Reasoning items and top-level Responses fields are dropped on re-render (pre-existing, out of scope).
3. No download resume for the NER model.
4. The `\nRTX_..` bare placeholder edge case (a bare placeholder right after a JSON escape is not restored).

## T1 results

Full report, test sets, bench source and scripts: `.grimoire/spikes/phase5-t1/` (RESULTS.md). Measured on macOS arm64 and Linux glibc aarch64 (amd64 not measured).

- **Model:** `knowledgator/gliner-pii-base-v1.0`, `onnx/model_quint8.onnx` (196,757,174 B, sha256 `0514c8fd…1d19`) + `tokenizer.json` (8,649,232 B, sha256 `ee028763…8ad1`), revision `5401231a6168725c3e8c7255a8992d6160db4f3d`, Apache-2.0. Labels `"person name"`, `"full address"`. `gliner-pii-small` does not load in gline-rs 1.1.0; `gliner_multi_pii-v1` needs ~1.3 GB RSS and loses recall on longer text.
- **Quality (60-line set, written for the spike, may be overfit):** at person 0.45 / address 0.15, Indonesian F1 0.90 person / 0.75 address; English 0.96 / 0.92. One global 0.5 threshold drops Indonesian address recall to ~0.3.
- **Cost:** load 0.6–0.8 s; peak RSS 0.4–0.6 GB Linux, 0.7–0.9 GB macOS; ~21 ms per short line, ~63 ms per 74-word chunk (4 threads).
- **Link mode:** `load-dynamic` works on macOS and Linux gnu (binary +~0 MB; ORT 1.20.1 library ~25 MB downloaded with the model, pinned sha256). Build with `ORT_LIB_LOCATION` set, or ort-sys still downloads ORT at build time. A missing library makes ort rc.9 panic: check the file and guard the load.
- **Docker:** no target change. The server is already glibc (`rust:1-slim-bookworm`, no `--target`; musl is only the cargo-chef download). The builder needs `g++` (tokenizers builds esaxx-rs). musl does not work in any variant.
- **Threads:** `GLiNER<SpanMode>` is `Send + Sync`; one `Arc<GLiNER>` shared by 4 threads scales almost linearly.

**Plan changes from T1 (apply in later tasks):**
- T4: manifest pins the model, tokenizer and the ORT 1.20.1 library per platform (macOS arm64, Linux x86_64, Linux aarch64); confirm dialog shows ~222 MB download and ~0.6–0.9 GB RAM.
- T5: thresholds per label (defaults person 0.5, address 0.3), not one global value. Chunk by sentence, ≤ ~60 words (gline-rs does not chunk and silently truncates after 512 words). Add Indonesian address cues (Jl./Jalan, Gg., RT/RW, Kel./Kec./Kab., 5-digit postal code) to lift address recall. Use the spike test sets as the ignored real-model test.
- T7: add `g++` to the Docker builder; set `ORT_LIB_LOCATION`/disable ort download in builds; `cargo deny` must cover gline-rs extras (hf-hub, ureq, onig, esaxx-rs); measure amd64.
- Risk: `ort = "=2.0.0-rc.9"` is an old pinned release candidate.
