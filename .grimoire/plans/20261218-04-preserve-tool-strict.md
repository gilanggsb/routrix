<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Preserve tool `strict` flag across Chat and Responses translation

_Run or resume: read `references/plan-execute.md`._

**Goal:** Preserve optional boolean `strict` on function tool definitions across `parse_tools` -> `NormalizedTool` -> Chat/Responses rendering so Routrix does not silently drop `strict: false` or `strict: true`, while keeping `strict` omitted when absent and leaving `parameters` untouched.
**Branch:** `subagent` (existing worktree `~/.herdr/worktrees/routrix/subagent`)
**Commits:** one per task on this branch (`T<n>: <summary>`), no push, no merge
**Approach:** Add `pub strict: Option<bool>` to `NormalizedTool` and render it only when `Some(bool)` in Chat and Responses - minimal, type-safe, preserves `strip_encrypted_content`, and works across both same-format and cross-format `Chat <-> Responses`. Rejected: same-format pass-through bypass (breaks `strip_encrypted_content` and still drops `strict` on `Chat <-> Responses`).
**Assumptions:** Existing opt-in local tracing (`ROUTRIX_DEBUG_TOOL_SCHEMA=1`, default off) in `tool_schema_debug.rs` stays in place on branch `subagent` so runtime isolation (`strict` absent vs `false`) can be re-verified after the fix; if it should be removed before final PR, handle in a separate cleanup task. This fix addresses the confirmed translator fidelity bug and does not claim `strict` alone caused upstream placeholder values. Ruling: Commit approved Stage 2-3 investigation tests and opt-in tracing first as a separate local commit on `subagent` before T1 - keeps T1 commit diff strictly scoped to T1 files - trivial to revert or drop if tracing is removed later (2026-12-18). Ruling: Kept existing 23 historical `status: done` plans in `.grimoire/plans/` untouched instead of auto-pruning - preserves repo history from `development` and avoids an out-of-scope bulk deletion - reversible anytime via explicit `clean` (2026-12-18).
**Out of scope:** No hardcode stripping of placeholder values (`model: ""` / `sessionID: "ses"`); no `parameters`/`required` rewriting; no Claude `strict` emission; no Docker VPS, production, or OpenCode config changes; no merge or push.
**Security:** Untrusted client JSON at `/v1/chat/completions` and `/v1/responses` could supply non-boolean `strict` values (type confusion / unexpected JSON pass-through): covered by T1 (`Value::as_bool` parsing + invalid-type edge-case test).
**Created:** 2026-12-18 19:05 WIB
**Updated:** 2026-12-18 19:22 WIB

## Tasks

### [x] T1. Preserve `strict: Option<bool>` in `NormalizedTool` parse and render

- Waits on: none
- Approval-gated: adds `pub strict: Option<bool>` field to publicly re-exported `NormalizedTool` (`apps/server/src/translate.rs`)
- Files:
  - `apps/server/src/features/gateway/translate/mod.rs` (edit)
  - `apps/server/src/features/gateway/translate/request_parse_helpers.rs` (edit)
  - `apps/server/src/features/gateway/translate/request_render.rs` (edit)
  - `apps/server/src/features/gateway/translate/tool_schema_debug.rs` (edit)
  - `apps/server/src/features/gateway/translate/tests.rs` (edit)
- Interface:
  - `NormalizedTool { pub name: String, pub description: Option<String>, pub parameters: Value, pub strict: Option<bool> }`
  - `parse_tools`: reads `strict` via `Value::as_bool` from `function.strict` (`OpenAi`), `src.strict` falling back to top-level `obj.strict` (`OpenAiResponses`), and `obj.strict` (`Claude`).
  - `render_openai_request` and `render_responses_request`: insert `"strict": Value::Bool(s)` only when `tool.strict` is `Some(s)`. `render_claude_request`: unchanged (never emits `strict`).
  - `tool_schema_debug::extract_normalized_tool_summaries`: reads `tool.strict` instead of hardcoding `StrictStatus::Absent`.
- Test:
  - Red-before-green: update `subagent_tool_strict_presence_and_value_across_chat_and_responses_matrix` first and observe failure before implementing the fix.
  - `subagent_tool_strict_presence_and_value_across_chat_and_responses_matrix`: asserts across all 4 directions (`Chat->Chat`, `Chat->Responses`, `Responses->Responses`, `Responses->Chat`) that `None -> None`, `Some(false) -> Some(false)`, `Some(true) -> Some(true)`.
  - `subagent_tool_parameters_preserved_across_chat_and_responses_matrix`: remains unchanged and passes (no drift in `parameters`/`required`/`pattern`).
  - `subagent_tool_strict_edge_cases_non_bool_nested_and_claude`: asserts non-boolean `strict` (`null`, `"false"`, `1`) is ignored (`None`), Responses nested `function.strict` is preserved, and `Chat->Claude` omits `strict` while preserving `input_schema`.
  - `tool_schema_debug::tests::enabled_request_trace_logs_only_allowlist_metadata_never_prompts_or_unknown_fields`: asserts `strict: "false"` across `inbound`, `normalized`, and `outbound`.
- Edge cases:
  - `strict` absent (`None`): outbound omits `"strict"` key (test: `subagent_tool_strict_presence_and_value_across_chat_and_responses_matrix`)
  - `strict` wrong type or `null` (`null`, `"false"`, `1`): ignored as `None`, outbound omits `"strict"` (test: `subagent_tool_strict_edge_cases_non_bool_nested_and_claude`)
  - Responses nested `function` wrapper with `strict`: preserved as `Some(bool)` (test: `subagent_tool_strict_edge_cases_non_bool_nested_and_claude`)
  - Target format `Claude`: `"strict"` omitted from Claude tool object (test: `subagent_tool_strict_edge_cases_non_bool_nested_and_claude`)
- Verify: `cargo fmt --check && cargo check --workspace --offline --locked && cargo check --workspace --features server/e2e-fixture --offline --locked && cargo test -p server features::gateway --offline --locked` -> exit 0, all gateway/translate/debug/streaming tests pass

## Review focus

- Public `NormalizedTool` struct compatibility across workspace and `e2e-fixture` feature: covered by T1 (`cargo check --workspace` both default and `e2e-fixture`)
- Untrusted non-boolean `strict` values never forwarded verbatim: covered by T1 (`subagent_tool_strict_edge_cases_non_bool_nested_and_claude`)
- Claude Messages tool schema stays clean (no OpenAI-only `strict` leaked): covered by T1 (`subagent_tool_strict_edge_cases_non_bool_nested_and_claude`)
- No regression in `parameters` / `required` / `pattern` preservation: covered by T1 (`subagent_tool_parameters_preserved_across_chat_and_responses_matrix`)
