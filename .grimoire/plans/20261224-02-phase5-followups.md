# Phase 5 follow-ups and gateway request passthrough

Status: approved 2026-12-24 (Part B first; recommendations accepted: separate branch, privacy scans only `metadata`, B4 in scope)
Date: 2026-12-24

## Goal

Close the open items from phase 5 (`20261224-01-privacy-firewall-phase5.md`, close-out section).
Exploration found that the "reasoning / top-level fields dropped" item is not privacy-specific:
the gateway always rebuilds the upstream body from `NormalizedChatRequest`, with privacy on or off.

## Findings (Explore, 2026-12-24)

- `NormalizedChatRequest` (`gateway/translate/mod.rs:90`) has 7 fields. There is no raw-forward path and
  no passthrough field. `build_upstream_request` (`executor_io/upstream.rs:22-40`) always renders it.
- Responses: top-level `previous_response_id`, `store`, `metadata`, `include`, `truncation`,
  `reasoning`, `text`, `parallel_tool_calls`, `user`, `service_tier`, `tool_choice` are dropped.
  Input items that are not message / function_call / function_call_output fall into the `_` branch
  (`request_parse_helpers.rs:5-40`) and become an **empty `user` message** (inferred; to be confirmed by a test).
- Chat and Claude: `top_p`, `stop`, `tool_choice`, `response_format`, `seed`, `user`, `stream_options`,
  `top_k`, `stop_sequences`, `thinking`, `metadata` are dropped. Image, file and document parts are dropped
  (`extract_text_field`, `collect_claude_block`). `reasoning_content` is parsed but never rendered.
- `parse_request` strips `encrypted_content` from the whole body (`request_parse.rs:14`). Reason unknown;
  check git blame before changing.
- NER download: one attempt per asset, `.part` deleted on any error, tmp wiped on start and restart
  (`download.rs:70-124`, `job.rs:30-89`, `store.rs:70-97`). Range would fit the outbound client.
- Loose restore: `\b` before a bare placeholder fails after a JSON escape like `\n`
  (`map.rs:141`, `map.rs:155`; stream mirror `hold.rs:101-106`).
- CI: `docker-smoke` (ci.yml:107-123) builds on the runner arch (amd64) with `load: true`; nothing reports size.

## Branches

- Part A (A1–A3) stays on `feat/privacy-firewall-phase5`: they are phase 5 follow-ups.
- Part B (B1–B4) is a gateway change for every request, so it gets its own branch from `development`:
  `fix/gateway-request-passthrough`, after the phase 5 PR is merged.

## Part A: phase 5 follow-ups

### [x] A1. Loose restore after a JSON escape · CODER: native
- Goal: `\nRTX_EMAIL_1` in JSON text (and `\t`, `\r`, `\"`, `\\`, `\/`, `\b`, `\f`, `\uXXXX`) restores like a bare placeholder after whitespace.
- Files: `privacy/redact/map.rs`, `privacy/stream_restore/hold.rs`, `stream_restore_tests/loose_tests.rs`.
- How: Rust regex has no lookbehind, so drop the leading `\b` in the JSON regex and check the boundary by hand:
  the char before is not a word char, or it is the letter of an escape sequence with an odd run of backslashes
  (reuse `starts_with_escaped_backslash`). Same rule in the stream hold.
- Acceptance: tests for each escape, non-stream and stream (split at every byte); `XRTX_EMAIL_1` and
  a literal `\\nRTX…`-style even-backslash case keep current behavior; exact matching unchanged.

### [x] A2. NER download retry and resume · CODER: native
- Goal: a dropped connection does not restart a 200 MB download from zero.
- Files: `privacy/ner/download.rs`, `job.rs`, `store.rs`, `ner/tests/*` (new test file if needed).
- How: per asset, up to 3 attempts with backoff (1 s, 4 s, 10 s) for network errors and 5xx only.
  Keep the `.part` on network error; on retry send `Range: bytes=<len>-`, accept only `206` with a matching
  `Content-Range`, otherwise restart from zero. Re-hash the existing prefix before appending. Hash mismatch,
  4xx, cancel, and size over the pinned size still delete the part. Restart of the server still wipes tmp
  (resume is within one job only, keeps the state model simple).
- Acceptance: local test server tests: drop mid-file then 206 resume (ok, hash right), server ignores Range (200) → restart,
  wrong Content-Range → restart, 3 failures → Failed, 404 → no retry, cancel during backoff → resting state.

### [x] A3. amd64 image size in CI · CODER: native
- Goal: know the amd64 image size and see it change per PR.
- Files: `.github/workflows/ci.yml` (docker-smoke), `docs/privacy-firewall.md` (number).
- How: after the smoke build, `docker image inspect routrix:smoke --format '{{.Size}}'` and write it to
  `$GITHUB_STEP_SUMMARY`. The number appears in the CI job summary; record it in the docs only if it matters (owner can read it per PR).
- Acceptance: workflow YAML valid (actionlint if installed); the step does not fail the job.

## Part B: gateway request passthrough (separate branch)

### [x] B1. Lock current behavior with tests · CODER: native
- Goal: tests that show what is dropped today, before any change.
- Files: new `gateway/translate/tests/passthrough_tests.rs`.
- Acceptance: tests for a Responses body with a `reasoning` item, `previous_response_id`, `store`,
  `metadata`, `include`; a Chat body with `tool_choice`, `response_format`, `top_p`, image part; a Claude body with
  `thinking`, `stop_sequences`, image block. Mark the expected-after-fix lines so B2–B4 flip them.

### [x] B2. Same-format passthrough of top-level fields · CODER: native
- Goal: when source format == target format, every unknown top-level field is sent upstream unchanged.
- Files: `translate/mod.rs` (add `passthrough: Map<String, Value>` + `source_format`), `request_parse.rs`, `request_render.rs`.
- How: parse keeps fields it does not model in `passthrough`; render merges them only when target format equals
  the source format, and never overrides fields the renderer sets (`model`, `messages`/`input`, `stream`, `tools`, …).
  Cross-format: map a small fixed set (`top_p`, `stop`↔`stop_sequences`, `tool_choice`, `user`, `metadata` where both support it), drop the rest.
- Routing note (from B1): `previous_response_id` and `store` only work on the same upstream account. Forward them only when the
  source and target format are both Responses; document that routing a chained conversation to another account will fail upstream (today it silently loses context).
- Privacy: `passthrough` is not scanned, except `metadata` and `instructions`-like free text (decision below).
- Acceptance: B1 tests flip; render matrix tests still pass; `make test-rust` passes.

### [x] B3. Responses input items: reasoning and unknown items · CODER: native
- Goal: no empty `user` message from unknown items.
- Files: `request_parse_helpers.rs`, `request_render.rs`, `translate/mod.rs`.
- How (changed after B1): the `encrypted_content` strip is deliberate (544d7237, plan 20261210-01: "stripped before upstream dispatch; never forwarded"),
  so a kept reasoning item would be invalid upstream (no encrypted content, and the gateway may route to another account).
  Drop `reasoning` and `item_reference` items in every format pair instead of turning them into an empty `user` message.
  Same-format only: keep other unknown items (e.g. built-in `*_call` items) as raw items in order; cross-format: drop them.
- Acceptance: B1 tests flip; a Responses→Responses round trip keeps item order; Responses→Chat has no empty message.

### [-] B4. Image and document parts (removed 2026-12-24)
- Dropped: branch `feat/gateway-image-support` (worktree `~/.herdr/worktrees/routrix/logo`) already adds image support (ContentPart model, parse, render, privacy walk).
- Merge order (owner, 2026-12-24): that branch merges first; then rebase this branch on it and resolve conflicts in
  `translate/{mod,request_parse,request_parse_helpers,request_render}.rs`, `privacy/walk.rs`, `privacy/guard_tests.rs`.
- B3 final (owner): every unknown Responses input item is dropped, incl. `web_search_call` and `image_generation_call`
  (they hold unscanned user text). No raw-item passthrough.
- After the rebase, flip or remove the `// after B4:` assertions in the passthrough tests to match the image branch.

## Decisions for the owner

1. Part B on a separate branch from `development` (recommended), or in this phase 5 branch?
2. Privacy and passthrough: scan only `metadata` (recommended; ids and enums stay untouched), or skip all passthrough fields?
3. B4 (images) in this plan, or a later plan?

## Verify (after the last task of each part)

`make test-rust`, `cargo build -p server` 0 warnings, `cargo fmt --check`, `cargo deny check`;
frontend unchanged unless a task says so; Playwright privacy specs on port 20193 for Part A.
