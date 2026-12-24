<!-- plan
status: done
phase: 1 of 1
-->
# Plan: gateway image support

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`. `Read first` paths are in that skill._

**Goal:** Images in client requests reach the model in every input and provider format, so clients (GILA Brain, OpenCode) stop getting "I see no image" with a 200.
**Branch:** feat/gateway-image-support
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Replace `NormalizedMessage.content: String` with `content: Vec<ContentPart>` - one clean model, no dual path. Rejected: `parts` next to `content` (two paths every reader must check), separate `images` vec (order breaks).
**Assumptions:** Source of facts: `.grimoire/handoff-image-support.md` (bug, evidence, decision log) and Explore reports of 2026-12-24. Remote URLs pass to the provider as is; Routrix never fetches (user). Firewall on + image: pass for now (user). Gateway body limit 32 MiB -> 128 MiB, no per-image limit (user, same as 9router). Assistant images: moved to a following `user` message when the target format rejects them, never silently dropped (user). Unknown models count as vision-capable, so a missing table entry never strips an image (alone: a false "no vision" hides the bug again). Text-only messages render `content` as a string, byte for byte as today.
**Open:** Final firewall rule for images (reject vs pass): not blocking, recorded in the handoff.
**Out of scope:** PDF, audio, files; fetching URLs; per-model vision override in the UI/DB; firewall image rule; the `401 dashboard auth denied` issue with both auth headers.
**Security:** (1) Base64 leaks to logs, usage, details, monitoring or debug: covered by T7. (2) Privacy walk skips text next to an image, or a custom regex rewrites base64 and corrupts it: covered by T5. (3) Body limit to 128 MiB raises memory per request: covered by T6 (limit test, privacy pipeline clones only text).
**Created:** 2026-12-24 21:31 WIB
**Updated:** 2026-12-25 WIB

Paths below are under `apps/server/src/`; `tr/` = `features/gateway/translate/`.

## Tasks

### [x] T1. ContentPart model, text behavior unchanged

- Loaded: references/code-rules.md (via task-runner coder); skills: none

- Waits on: none
- Read first: references/code-rules.md
- Files: tr/mod.rs (edit), every `NormalizedMessage` builder and reader the compiler names (edit), privacy walk only as `text` passthrough
- Interface: `enum ContentPart { Text(String), Image(ImagePart) }`; `struct ImagePart { source: ImageSource, detail: Option<String> }`; `enum ImageSource { Base64 { media_type: String, data: String }, Url(String) }`; `NormalizedMessage.content: Vec<ContentPart>`; `fn text(&self) -> String` (joined Text parts); `fn has_images(&self) -> bool`; `fn from_text(String) -> Vec<ContentPart>`. Renderers: no image -> string as today.
- Test: all 50 existing translate tests and privacy tests pass with no edits to their expected output. New `text_only_message_renders_identical_string` per renderer.
- Edge cases: empty text: `content` empty vec renders `""` as today (test: `empty_content_renders_empty_string`).
- Verify: `cargo test -p <server crate>` -> all pass, 0 expected-output changes in `git diff` of test files.

### [x] T2. Parse OpenAI chat and Responses images

- Loaded: references/code-rules.md (earlier, via coder); skills: none

- Waits on: T1
- Read first: references/code-rules.md
- Files: tr/request_parse_helpers.rs (edit: `extract_text_field` -> `extract_parts`), tr/request_parse.rs (edit), tr/tests/image_parse_tests.rs (new)
- Interface: `fn extract_parts(value: &Value) -> Vec<ContentPart>` keeps text, thinking (as today) and images in order. Chat `image_url{url,detail}`, Responses `input_image{image_url,detail}`, in user, assistant, `tool` and `function_call_output`. Unknown part types: `tracing::warn!(part_type, count)`, never data.
- Test: `chat_data_uri_image_parsed`, `chat_https_url_image_parsed`, `responses_input_image_parsed`, `mixed_text_image_order_kept`, `image_only_message_kept`, `tool_message_image_kept`, `function_call_output_image_kept`.
- Edge cases: malformed data URI (no `;base64,`): 400 with clear message (test: `malformed_data_uri_rejected`). Missing url: 400. `detail` absent: `None`.
- Verify: `cargo test image_parse` -> pass.

### [x] T3. Parse Claude images

- Loaded: references/code-rules.md (earlier, via coder); skills: none

- Waits on: T1
- Read first: references/code-rules.md
- Files: tr/request_parse.rs (edit `collect_claude_block`, `parse_claude_blocks`, tool_result branch), tr/tests/image_parse_tests.rs (edit)
- Interface: `image{source:{type:"base64",media_type,data}}` and `{type:"url",url}` -> `ImagePart`; images inside `tool_result.content` kept; image-only turn pushed.
- Test: `claude_base64_image_parsed`, `claude_url_image_parsed`, `claude_tool_result_image_kept`, `claude_image_only_turn_kept`.
- Edge cases: unknown source type: 400. Empty data: 400.
- Verify: `cargo test image_parse` -> pass.

### [x] T4. Render images for 3 provider formats

- Loaded: references/code-rules.md (earlier, via coder); skills: none

- Waits on: T2, T3
- Read first: references/code-rules.md
- Files: tr/request_render.rs (edit), tr/tests/image_matrix_tests.rs (new)
- Interface: has images -> content array in target shape (chat `image_url` with data URI or url; Claude `image` base64/url source; Responses `input_image`). Claude tool_result and Responses function_call_output keep images inline. OpenAI chat `tool` images and assistant images (Claude, chat) move to one synthetic `user` message right after, text marker `[image from tool call <id>]` / `[image from assistant turn]`.
- Test: `image_matrix_3x3_keeps_bytes_media_type_order` (each input x each target), `chat_tool_images_move_to_user_after_tool_block`, `assistant_image_moved_to_user`, `text_only_matrix_unchanged`.
- Edge cases: several tool results with images in a row: one user message after the last tool message, in order. Data URI round trip keeps media type.
- Verify: `cargo test image_matrix` -> pass; full translate tests pass.

### [x] T5. Privacy walk and token count ignore image data

- Loaded: references/code-rules.md (earlier, via coder); skills: none

- Waits on: T1
- Read first: references/code-rules.md
- Files: features/privacy/walk.rs, features/privacy/pipeline.rs, features/gateway/handlers.rs (edit)
- Interface: walk visits only `ContentPart::Text`. Pipeline inline-size check counts text bytes only. `count_tokens` (handlers.rs:191) counts text chars/4 + fixed 1_000 tokens per image (assumption, matches common provider ballpark).
- Test: `secret_next_to_image_is_redacted_image_untouched`, `custom_regex_matching_base64_does_not_touch_image`, `count_tokens_ignores_base64`.
- Edge cases: image-only message under firewall: passes, no scan error.
- Verify: `cargo test privacy` and `cargo test count_tokens` -> pass.

### [x] T6. Body limit 128 MiB

- Loaded: references/code-rules.md (earlier, via coder); skills: none

- Waits on: none
- Read first: references/code-rules.md
- Files: shared/http/mod.rs:83 (edit only `MAX_GATEWAY_BODY_BYTES`, not the import limit), api_tests/gateway_body_limit_tests.rs, deploy/README.md:110, docs/deployment.md:163 (nginx `client_max_body_size 128m`)
- Test: existing body-limit tests updated to 128 MiB boundary: just under -> accepted, just over -> 413.
- Edge cases: import limit stays 32 MiB (test unchanged).
- Verify: `cargo test gateway_body_limit` -> pass.

### [x] T7. No base64 in any output

- Loaded: references/code-rules.md, references/code-rules-review-checklist.md (via coder/reviewer); skills: none

- Waits on: T4
- Read first: references/code-rules.md, references/code-rules-review-checklist.md
- Files: one canary test file near tool_schema_debug.rs:646 (new); fixes only where it fails
- Test: `image_base64_canary_never_logged`: request with a unique base64 canary through executor; canary absent from tracing output, usage rows, request details, monitoring snapshot, debug trace.
- Verify: `cargo test image_base64_canary` -> pass.

### [x] T8. Vision flag per model

- Loaded: references/code-rules.md (earlier, via coder); skills: none

- Waits on: T4
- Read first: references/code-rules.md
- Files: shared/http/model_caps.rs (new) or next to `known_model` (monitoring_metadata.rs:220), features/gateway/executor_io/upstream.rs:31 (edit)
- Interface: `fn supports_vision(model: &str) -> bool`: name-pattern table of known text-only models (e.g. deepseek, gpt-3.5, o1-mini, o3-mini); default true. Before `render_request` per candidate: if false, replace images with text `[image omitted: model has no vision support]`, keep order; log model + count.
- Test: `text_only_model_gets_placeholder`, `vision_model_keeps_image`, `unknown_model_keeps_image`, `fallback_to_text_only_candidate_strips_only_that_attempt`.
- Verify: `cargo test vision` -> pass.

### [x] T9. Docs

- Loaded: none; skills: none

- Waits on: T4, T5, T8
- Read first: none: docs only
- Files: docs/privacy-firewall.md (Non-goals: images now pass, pixels not scanned, open item), user docs for gateway (input shapes, URL pass-through, tool/assistant image move, vision placeholder, 128 MiB)
- Verify: `grep -n "no images are sent" docs/` -> no match.

### [x] T10. Full run and live check

- Loaded: none; skills: ardia
- Live (2026-12-25, branch image on a copy of routrix-data, test key via Ardia): text-only vs image input tokens: gemini-3.8-flash chat 18->1098, claude-haiku-5.5 chat 34->244, claude-haiku-5.5 /v1/messages 34->244, gpt-6-luna /v1/responses 24->217; all answered "NOTA 7429 / Tujuan Wonosobo". deepseek-v4-flash got the placeholder (21->32 tokens, answered NO IMAGE, 200). https URL pass-through: gemini-3.8-flash and claude-haiku-5.5 described an httpbin PNG correctly; a Wikimedia URL failed at the provider (their download), not in Routrix.

- Progress: `make test-rust` exit 0 (server lib 838 passed x2, 0 failed). Clippy `-D warnings`: 47 errors, same count as base d30b848, none new. Live check waits on the user.

- Waits on: T1-T9
- Read first: none: verification only
- Verify: full server `cargo test` and clippy -> pass. Live (user runs or approves, deployed build): "NOTA 7429" image on one model per format returns "7429", input tokens higher than text only; Gemini with https URL tested and result recorded; a DeepSeek model returns the placeholder answer, not an error.

### [x] T11. Clear pre-existing clippy errors

- Loaded: references/code-rules.md (via coder); skills: none

- Waits on: T10
- Read first: references/code-rules.md
- Files: files named by `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` (47 errors at base d30b848)
- Interface: no behavior change; lint fixes only (Default struct init, too_many_arguments via allow or param struct where small, unused_io_amount via write_all/read_exact)
- Test: existing suite unchanged
- Edge cases: none: lint-only
- Verify: clippy `-D warnings` -> exit 0; `make test-rust` -> exit 0

## Review focus

- Text-only translation drifts after the type change: T1, T4 (`text_only_matrix_unchanged`).
- Image silently lost on some path (tool result, assistant, image-only turn): T2, T3, T4.
- Base64 leaks or gets redacted: T5, T7.
