<!-- plan
status: done
phase: 1 of 2
-->
# Plan: Opt-in Usage tool for Local Chat Playground

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`. `Read first` paths are in that skill._

**Goal:** Let Local Chat read and curate Usage data through a server-side tool, only after the user opts in, without leaking raw IDs or error bodies to the upstream model.
**Branch:** feat/local-chat-usage-tool
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Server-side tool loop inside the dashboard chat handler - auth, opt-in, and aliasing stay on the server. Rejected: client-side tool loop (opt-in and redaction would be enforceable only in the UI; usage data would round-trip through the browser).
**Assumptions:** Tools are read-only. Tool rounds capped at 4 per turn. Request-details rows capped at 50 per call; periods reuse `USAGE_PERIODS`. Alias map lives per chat request (rebuilt each turn from a stable hash-free counter; sent to UI in an SSE event, never stored). Tool results pass through the privacy firewall like other content (T2 verifies). Works with any model; if upstream rejects `tools`, the turn falls back to a plain answer with a notice. Tool rounds run non-streamed upstream; only the final answer streams.
**Out of scope:** Raw error on-demand with per-request user approval (phase 2). Write actions. Trusted-provider allowlist.
**Security:** (1) Opt-in bypass by crafted request (`attachUsage: true` while global flag off): covered by T2 test. (2) Raw key/connection IDs or error preview body reaching upstream: covered by T1 tests. (3) Restricted session/API key reading usage it cannot see on the Usage page: covered by T2 (tool reuses the same auth context as usage handlers).
**Next phase:** Phase 2 - raw error on-demand with approve click in chat.
**Created:** 2026-12-27 19:20 (WIB)
**Updated:** 2026-12-27 19:20 (WIB)

## Tasks

### [x] T1. Usage tool core: queries, aliasing, error categories (server)

- Waits on: none
- Read first: references/code-rules.md
- Files: apps/server/src/features/usage/chat_tool.rs (new), apps/server/src/features/usage/mod.rs (edit)
- Interface: `fn usage_tool_definitions() -> Vec<ToolDef>` (tools: `usage_stats{period}`, `usage_breakdown{period, group: providers|models|accounts|apiKeys, limit}`, `usage_request_details{period, provider?, model?, status?, page}`); `fn run_usage_tool(db, name, args_json, &mut AliasMap) -> Result<serde_json::Value, ToolError>`; `struct AliasMap` with `alias(kind, real_id) -> String` (`key_A`, `conn_A`, ...) and `entries() -> Vec<(alias, display_name)>`. Error preview replaced by `{status, category: rate_limit|auth|quota|timeout|upstream|unknown, provider}`.
- Test: `usage_tool_aliases_ids`: output JSON contains no real apiKeyId/connectionId, same ID gets same alias; `usage_tool_drops_error_preview`: no preview text, category set; `usage_tool_caps_rows`: details ≤ 50; `usage_tool_rejects_bad_args`: unknown tool/period -> ToolError.
- Edge cases: empty usage DB: zero totals, empty lists; deleted key still in history: alias with display name "deleted key"; unknown error shape: category `unknown`.
- Verify: `cargo test usage_tool` -> all pass

### [x] T2. Opt-in flag and server tool loop in dashboard chat

- Waits on: T1
- Read first: references/code-rules.md
- Files: apps/server/src/features/settings/* (edit: add `chatUsageAccess: bool`, default false, accepted by PATCH), apps/server/src/features/gateway/handlers.rs (edit), apps/server/src/features/gateway/dashboard_tools.rs (new)
- Interface: request body gains optional `attachUsage: bool`. Loop runs only when `attachUsage && settings.chatUsageAccess`. Tool rounds call upstream non-streamed with `tools`; executes via `run_usage_tool`; final answer streams. New SSE events: `{"routrix":{"type":"tool","name","status":"running|done|error"}}` and `{"routrix":{"type":"aliases","entries":[[alias,name]]}}`.
- Test: `attach_usage_ignored_when_flag_off`: no tools sent upstream; `tool_loop_executes_and_streams_final`: mock upstream tool_call -> result -> final text; `tool_loop_caps_rounds`: stops at 4 with notice; `tool_result_goes_through_firewall`: firewall sees tool content; `upstream_rejects_tools_falls_back`.
- Edge cases: settings PATCH with old clients (no key): flag stays false; tool error: sent to model as error result, chat continues; client disconnect mid-loop: loop stops.
- Verify: `cargo test -p <server crate> gateway` and `cargo test settings` -> all pass

### [x] T3. Usage page toggle + Playground attach button and alias display

- Waits on: T2
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: frontend/web/src/features/usage/ui/* (edit: toggle card, reuse pricing-sync settings pattern), frontend/web/src/features/settings/logic/settings*.ts (edit), frontend/web/src/features/dashboard/logic/chat-pure.ts, chat.ts, state/chat-state.svelte.ts, ui/DashboardChatPanel.svelte (edit), frontend/web/tests/chat-usage-tool.test.ts (new, added to `test:unit`)
- Interface: `ChatCompletionRequest.attachUsage?: boolean`; per-pane `usageAttached` state (default off, button hidden when global flag off); `readChatStream` handles `routrix.tool` (shows "Reading usage…" chip) and `routrix.aliases`; `dealiasText(text, entries) -> string` applied on render only.
- Test: `buildChatCompletionRequest includes attachUsage only when attached`; `dealiasText replaces key_A with name, leaves unknown aliases`; `readChatStream parses tool and aliases events`.
- Edge cases: flag turned off while pane attached: button hides, next request sends false; alias inside code block: still replaced; very long names: truncated in chip.
- Verify: `npm run check && npm run test:unit` (frontend/web) -> 0 errors, all pass

### [x] T4. Docs

- Waits on: T3
- Read first: none: docs only
- Files: docs/privacy-firewall.md (edit: Local Chat usage tool section), docs/usage or README section (edit)
- Interface: explains opt-in layers, what data leaves to the upstream provider, aliasing, error categories.
- Test: none: docs
- Edge cases: none: docs
- Verify: links resolve; manual read

## Review focus

- Opt-in enforced on server, not UI: T2
- No raw IDs / error bodies in tool output: T1
- Streaming still works for normal chats (no attach): T2 regression test

## Later phases

- Phase 2: raw error on-demand (`usage_error_detail{requestId}` tool pauses the loop, UI shows approve/deny, server sends masked raw body only after approve) - plan after phase 1 ships

## Rulings (2026-12-27)

- Ruling: global toggle lives on the Settings page, not Usage - existing settings pattern lives there - cost if wrong: move one card.
- Ruling: when attached, final answer is not streamed live; tool/alias frames arrive with the answer - executor tool rounds are non-streamed - cost if wrong: add live streaming of the final round later.
- Ruling: firewall coverage of tool results proven at walker level, not end to end.
- Note: reviewer never ran and no per-task commits exist - sandbox blocks git in this worktree.
