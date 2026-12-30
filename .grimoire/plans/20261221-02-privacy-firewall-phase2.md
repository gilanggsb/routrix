<!-- plan
status: done
phase: 2 of 5
-->
# Plan: Privacy firewall phase 2 (reversible redaction)

_Run or resume: read `references/plan-execute.md`._

**Goal:** Replace detected values in the request with placeholders before it reaches the provider, and put the original values back in the client response (JSON and real-time SSE, 3 client formats), so users keep working while sensitive data never leaves Routrix.
**Branch:** feat/privacy-firewall-phase2 (from `feat/privacy-firewall-phase1`, which is not merged yet)
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Redact `NormalizedChatRequest` in place before `ExecutionContext` is built (the upstream body is rendered from it), and restore on client-format data at the three send points: `executor_io.rs:445` (non-streaming), `emit_translated_sse_frames` and `finalize_stream_tail` (streaming), with a hold-back buffer per channel. Rejected: buffer the full stream when redaction happens (users lose real-time output exactly when it matters); restore in the OpenAI intermediate format (forces translation on same-format passthrough, which is stable today).
**Decided with user (grill 2026-12-21):** action per category: mode `off | log_only | redact | block`, category `log_only | redact | block`; streaming stays real-time, with detailed tests, readable logic, and every edge case handled; NIK and CARD are redacted with the last 4 digits visible (`<RTX_CARD_1_4321>`); a request-side guard failure rejects the request (`privacy_internal_error`, no `fail_open` option) and must be visible to the admin: server warn log, `guardError` in request details, red badge in Usage, request id in the client error; shadow check in `log_only` (redact and restore run silently, the original is sent, the result is recorded).
**Assumptions:** placeholder `<RTX_<TYPE>_<n>>`, types EMAIL, PHONE, NIK, CARD, IP, SECRET (credentials), ASCII only; numbering is deterministic by first appearance (system, then messages in order), with numbers that already appear literally in the input skipped, so prompt caching still hits; the restorer only replaces placeholders that are in this request's map; system hint on by default (one sentence appended to `system`, created when absent); "Recommended" preset: credential `block`, NIK, CARD, EMAIL, PHONE `redact`, IP `log_only`; default install stays `log_only`; response header `X-Routrix-Privacy: redacted=N;restored=N;unresolved=N` only when the mode is not `off`; a response-side restore failure sends the placeholder version and is recorded (`unresolved`, `restore_invalid`), never rejected; map values live in `SecretString` (phase 1, zeroized on drop) and are dropped with the request.
- Ruling: `restore_client_json(&mut Value, &RedactionMap)` takes no `ClientFormat` - one walk over JSON-text keys covers all 3 formats - cost if wrong: add the parameter later (2026-12-21).
- Ruling: placeholders written as `\u003cRTX_...\u003e` inside JSON-text fields are restored too (stream and non-stream) - some providers HTML-escape `<` - cost if wrong: small extra match logic (2026-12-21).
- Ruling: `FormatLabel` stands in for the spec's `ClientFormat` (no such type in code) (2026-12-21).
**Out of scope:** Betterleaks catalog, key-shape heuristic, custom rules (phase 3); per-key policy, Privacy page, replay and Test text (phase 4); loose placeholder matching (`<rtx_email_1>` is only counted as `nearMiss`); `fail_open`.
**Security:** a value reaches the provider after redaction (missed field, guard skipped): covered by T3 (rescan guard, capture test on the upstream body); a value leaks into logs, request details, or headers: covered by T3, T6 (DB and log scans in e2e tests); restore inserts a value into the wrong place or breaks tool JSON: covered by T2, T4, T5 (escaping by context, round-trip property tests).
**Previous phase:** .grimoire/plans/20261221-01-privacy-firewall-phase1.md
**Approved:** 2026-12-21, all tasks CODER native (user)
**Created:** 2026-12-21 16:20 (+07:00)
**Updated:** 2026-12-21 21:28 (+07:00)

## Tasks

### [x] T1. Redact in the policy (CODER: native)

- Waits on: none
- Files: `features/privacy/policy.rs`, `policy_tests.rs`, `api_tests/privacy_policy_tests.rs` (edit)
- Interface: `Mode::Redact`, `Action::Redact`; JSON values `"redact"`; `PrivacyPolicy::recommended()` per Assumptions; PATCH with an unknown action still returns 400.
- Test: `redact_mode_parses_and_missing_category_follows_it`, `recommended_preset_matches_plan`, `settings_patch_accepts_redact`.
- Edge cases: stored phase 1 policy without `redact`: parses unchanged.
- Verify: `make test-rust` -> pass

### [x] T2. Placeholders, RedactionMap, and in-place redaction (CODER: native)

- Waits on: T1
- Files: `features/privacy/redact.rs`, `redact_tests.rs` (new), `walk.rs`, `types.rs`, `mod.rs` (edit)
- Interface: `redact_request(&mut NormalizedChatRequest, &[Finding], &PrivacyPolicy) -> RedactionMap`; `RedactionMap::restore_text(&str) -> Restored { text, restored, unresolved }`; `RedactionMap::restore_json_text(&str)` (value JSON-escaped, no quotes); `RedactionMap::is_empty()`; a mutating walker over the same fields as `walk_request`; tool arguments are parsed, string leaves replaced, re-serialized only when changed, raw text when not valid JSON.
- Test: `same_value_same_placeholder`, `numbering_follows_first_appearance`, `literal_placeholder_in_input_is_skipped`, `card_and_nik_keep_last_four`, `tool_arguments_stay_valid_json` (value with quotes, backslash, newline), `overlapping_findings_take_longest`, `hint_added_once_and_creates_system`, `proptest_restore_of_redact_is_identity`.
- Edge cases: two findings on the same span: one placeholder; value inside a JSON-escaped PEM key: found and replaced in decoded form; multibyte text around a value: byte ranges stay on char boundaries.
- Verify: `make test-rust` -> pass

### [x] T3. Request guards, executor wiring, and shadow check (CODER: native)

- Waits on: T2
- Files: `features/privacy/mod.rs`, `features/gateway/executor.rs`, `executor_io.rs`, `api_tests/privacy_gateway_tests.rs` (edit), `features/privacy/guard.rs` (new)
- Interface: `evaluate_request` keeps findings and returns `RedactionOutcome { report, map, guard_error }`; guards run after redaction: rendered body parses for every candidate format, rescan finds zero findings of redacted categories, `restore(redacted) == original` per field; failure -> HTTP 500 `{"error":"privacy check failed","code":"privacy_internal_error","requestId":"..."}`, nothing sent upstream, one `warn` log line with request id, stage, reason, field path, category; `guardError { stage, reason, field, category }` in request details with reasons `render_invalid | rescan_found_value | roundtrip_mismatch | tool_args_invalid | scan_panic`; `log_only` runs redaction and guards on a copy and sends the original (`shadow: { ok, reason? }`); `X-Routrix-Privacy` header set on both response paths.
- Test: `redact_sends_placeholders_upstream` (captured upstream body has no planted value), `guard_failure_returns_500_and_sends_nothing` (forced through a `#[cfg(test)]` hook), `guard_failure_is_logged_without_values`, `log_only_shadow_sends_original_and_records_result`, `block_still_wins_over_redact`, `local_chat_redacts_with_global_policy`.
- Edge cases: Mode `off`: no scan, no header; only `log_only` findings: nothing rewritten, no hint.
- Verify: `make test-rust` -> pass

### [x] T4. Non-streaming restore (CODER: native)

- Waits on: T3
- Files: `features/privacy/restore.rs`, `restore_tests.rs` (new), `features/gateway/executor_io.rs`, `api_tests/privacy_gateway_tests.rs` (edit)
- Interface: `restore_client_json(&mut Value, ClientFormat, &RedactionMap) -> RestoreStats { restored, unresolved, near_miss, restore_invalid }`; plain text keys get the raw value, JSON-text keys (`function.arguments`, Responses `arguments`) get the escaped value, Anthropic `tool_use.input` strings get the raw value; tool arguments that were valid JSON before restore must stay valid, else that field keeps placeholders and `restore_invalid` is counted; runs before the send at `executor_io.rs:445`; stats go to request details and the header.
- Test: `restores_text_and_tool_args_for_each_client_format` (3 client formats x 3 provider formats with a scripted upstream), `invented_placeholder_left_as_is`, `lowercase_placeholder_counts_near_miss`, `value_with_quote_keeps_tool_args_valid`.
- Edge cases: response without placeholders: body unchanged byte for byte after parse and serialize.
- Verify: `make test-rust` -> pass

### [x] T5. Streaming restorer core (CODER: native)

- Waits on: T4
- Files: `features/privacy/stream_restore.rs`, `stream_restore_tests.rs` (new)
- Interface: `StreamRestorer::new(Arc<RedactionMap>, ClientFormat)`; `fn on_frame(&mut self, frame: SseFrame) -> Vec<SseFrame>`; `fn finish(&mut self) -> Vec<SseFrame>`; `fn stats(&self) -> RestoreStats`. One buffer per channel (OpenAI `choices[i]` x content, reasoning, tool call `j`; Anthropic block `index`; Responses `output_index` + kind). Hold back a tail only while it can still become a map placeholder (prefix of `<RTX_`, max 40 bytes), release it as is past the limit. Flush a channel before its end frame: OpenAI `finish_reason` or `[DONE]`; Anthropic `content_block_stop`, `message_delta`, or `message_stop`; Responses `*.done`, `response.completed`. Full-text events (`message_start`, `response.output_text.done`, `response.output_item.done`, `response.completed`) are restored like non-streaming JSON. Each format is a small table-driven adapter; no format logic in the buffer code.
- Test: `split_at_every_byte_position` for each format (text, reasoning, tool args), `two_channels_interleaved`, `tail_released_at_limit`, `flush_on_cross_format_gaps` (no `content_block_stop`, no `.done`), `escape_in_partial_json`, `proptest_random_chunking_equals_non_streaming_restore`.
- Edge cases: `<` at the very end of the stream: released by `finish`; frame that fails to parse: forwarded unchanged and counted; empty delta after hold-back: frame still sent if it carries other fields (usage, finish).
- Verify: `make test-rust` -> pass

### [x] T6. Wire the streaming restorer and e2e matrix (CODER: native)

- Waits on: T5
- Files: `features/gateway/streaming.rs`, `api_tests/privacy_gateway_tests.rs`, `api_tests/helpers.rs` (edit)
- Interface: restorer lives in `StreamRelayState`, map in `StreamResponseContext`; runs after usage extraction and before each send at both choke points; `finish` runs before the final frames; stats saved with the stream's request details.
- Test: `stream_restore_matrix` (3 client formats x 3 provider formats, upstream splits a placeholder across chunks), `usage_counts_unchanged_with_restore`, `client_disconnect_drops_map`, `db_and_logs_hold_no_planted_value` (full DB and captured log scan after the matrix).
- Edge cases: upstream sends no `[DONE]`: buffered tail still flushed on stream end.
- Verify: `make test-rust` -> pass

### [x] T7. Settings and Usage UI for redact (CODER: native)

- Waits on: T3
- Files: `frontend/web/src/features/settings/ui/PrivacyFirewallCard.svelte`, `features/settings/logic/privacy-pure.ts`, `features/usage/ui/RequestDetailsPanel.svelte`, `tests/feature-logic.test.ts`, `tests/privacy-firewall-ui.spec.ts` (edit), `docs/privacy-firewall.md` (edit: phase 2 decisions)
- Interface: mode and per-category selects gain `redact`; confirmation dialog copy for `redact` explains placeholders and restore; Usage shows redacted and restored counts, `shadow` result, and a danger badge "privacy error" with stage and reason when `guardError` is present; tones per `DESIGN.md`.
- Test: unit tests for the new options and preset; Playwright: guard error badge visible, 390 and 1440 px without overflow.
- Edge cases: detail from phase 1 (no redaction fields): shows as before.
- Verify: `npm run test:unit`, `npm run check`, `npm run build`, privacy Playwright spec -> pass

### [x] T8. Tool calls in cross-format stream translation (CODER: native)

- Waits on: T6
- Files: `features/gateway/translate/sse_to_client.rs`, `features/gateway/translate/tests.rs`, `api_tests/privacy_gateway_tests.rs` (edit)
- Interface: OpenAI-chunk -> Anthropic stream emits `content_block_start` (`text` or `tool_use` with id and name), `content_block_delta` (`text_delta` or `input_json_delta.partial_json`), `content_block_stop` per block, `stop_reason: "tool_use"` when tool calls end the turn; OpenAI-chunk -> Responses stream emits `response.output_item.added` (`function_call` with call_id and name), `response.function_call_arguments.delta`, `response.function_call_arguments.done`, `response.output_item.done`, and the calls in `response.completed.output`. Text-only streams keep their current frames plus the block start/stop frames Anthropic clients expect.
- Test: `openai_stream_to_claude_keeps_tool_calls`, `openai_stream_to_responses_keeps_tool_calls` (frames aggregate back to the same calls, parallel calls included); the `stream_restore_matrix` asserts restored tool args in all 9 combos.
- Edge cases: text then tool call in one turn: text block closes before the tool block opens; tool call with no id: `call_{i}` as in phase 1 T7.
- Verify: `make test-rust` -> pass

### [x] T9. Stream restore stats and long backslash runs (CODER: native)

- Waits on: T8
- Files: `features/privacy/stream_restore.rs`, `stream_restore_tests.rs`, `features/gateway/streaming.rs`, `api_tests/privacy_gateway_tests.rs` (edit)
- Interface: backslash parity for JSON-text lanes is tracked per lane across released text, so a run of any length never changes whether `\u003c` is an escape; when the map is not empty, one SSE comment line `: x-routrix-privacy redacted=N;restored=N;unresolved=N` is sent right before the stream's final frame (comments are ignored by SSE clients).
- Test: `backslash_run_longer_than_window_keeps_parity` (stream and split at every byte), `stream_ends_with_privacy_comment`, `no_comment_when_nothing_redacted`; existing SDK-shape tests still parse the stream.
- Edge cases: client disconnect before the end: no comment, no panic.
- Verify: `make test-rust` -> pass

### [x] T10. Close the last stream edge cases (CODER: native)

- Waits on: T9
- Files: `features/gateway/translate/sse_to_client.rs`, `features/gateway/translate/tests.rs`, `features/gateway/streaming.rs`, `features/privacy/stream_restore.rs`, `api_tests/privacy_gateway_tests.rs` (edit)
- Interface: a tool block's `content_block_start` (Claude) and `output_item.added` (Responses) wait until the tool name is known, buffering its argument deltas; a tool that ends with no name still opens with an empty name, and a warn is logged; translator warn logs carry the gateway request id; the `x-routrix-privacy` comment is also sent before `response.failed` and `response.incomplete`.
- Test: `late_tool_name_is_kept` (name arrives after the first argument deltas, both formats), `translator_warn_uses_gateway_request_id`, `privacy_comment_before_failed_and_incomplete`.
- Edge cases: name never arrives: empty name and one warn, no lost arguments.
- Verify: `make test-rust` -> pass

## Review focus

- A planted value reaches the upstream, DB, logs, or headers: T3, T6
- Split placeholder or escaping breaks a stream or tool JSON: T5, T6
- Guard failure is silent or exposes values: T3, T7

## Later phases

- Phase 3: Betterleaks catalog, tokenizer filters, key-shape heuristic, custom rules, per-message cache
- Phase 4: per-key policy (schema v8), Privacy page, aggregate tables, replay and Test text
- Phase 5: optional NER and tuning
