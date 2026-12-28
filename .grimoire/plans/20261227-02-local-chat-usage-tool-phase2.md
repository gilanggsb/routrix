<!-- plan
status: done
phase: 2 of 2
-->
# Plan: Local Chat usage tool - follow-ups and raw error on-demand

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`. `Read first` paths are in that skill._

**Goal:** Close the open items from phase 1 (toggle placement, live streaming, stable aliases, UI check) and add raw error access with per-request user approval.
**Branch:** feat/local-chat-usage-tool (continue; phase 1 commits already here)
**Commits:** one per task (`T<n>: <summary>`), no push. Git is blocked by macOS in the agent session, so commits run through a script the user executes.
**Approach:** Keep the server-side loop; stream only the final upstream round; stable aliases from a keyed hash; approval as a paused tool call resumed by a second request. Rejected: client-held alias map (client cannot know real IDs), server-side session store for approval (new state to expire and secure).
**Assumptions:** Alias = `key_`/`conn_` + first 6 hex of HMAC-SHA256(server secret, id); reuse the existing server secret/key material, no new dependency if an HMAC crate is already in Cargo.lock (else stop and ask). The toggle moves to the Usage page and is removed from Settings (one place only). Approval token is single-use, bound to requestId and session, expires in 5 minutes. Raw error is the stored masked preview, never a fresh upstream fetch.
**Out of scope:** Write actions; trusted-provider allowlist.
**Security:** (1) Forged approval (client approves a requestId the model never asked for, or replays a token): covered by T8 tests. (2) Alias reversible by the provider: HMAC with server secret, covered by T5 test (alias differs across secrets). (3) Raw error leaking unmasked secrets: reuse masking, covered by T8 test with a seeded secret.
**Previous phase:** .grimoire/plans/20261227-01-local-chat-usage-tool.md
**Created:** 2026-12-27 21:30 (WIB)
**Updated:** 2026-12-27 21:30 (WIB)

## Tasks

### [x] T5. Stable aliases across turns

- Waits on: none
- Read first: references/code-rules.md
- Files: apps/server/src/features/usage/chat_tool.rs, chat_tool_tests.rs (edit)
- Interface: `AliasMap::new(secret: &[u8])`; `alias(kind, id)` deterministic per secret.
- Test: `alias_stable_across_maps`: two maps, same id -> same alias; `alias_differs_by_secret`; `alias_collision_extends_length`: 6-hex collision -> longer suffix.
- Edge cases: missing secret: fail closed (tool error), not fall back to plain ids.
- Verify: `cargo test --manifest-path apps/server/Cargo.toml --lib usage_tool alias` -> pass

### [x] T6. Stream the final answer live

- Waits on: T5
- Read first: references/code-rules.md
- Files: apps/server/src/features/gateway/dashboard_tools.rs, handlers.rs, api_tests/dashboard_usage_tool_tests.rs (edit)
- Interface: tool rounds stay non-streamed; when a round returns no tool_calls, re-issue nothing - instead the loop requests each round with `stream: true` and buffers only until it sees tool_calls or content; content rounds are proxied chunk by chunk. `routrix` tool frames are sent live as each tool runs; aliases frame before the first content chunk.
- Test: `final_round_streams_chunks`: client receives ≥2 content chunks; `tool_frames_arrive_before_content`; existing loop tests still pass.
- Edge cases: upstream mixes content and tool_calls in one stream: treat as tool round, drop partial content; disconnect mid-stream: loop stops.
- Verify: `cargo test --manifest-path apps/server/Cargo.toml --lib dashboard_usage` -> pass

### [x] T7. Move toggle to the Usage page

- Waits on: none
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: frontend/web/src/features/usage/ui/* (edit), usage state (edit: load/save `chatUsageAccess` via settings API), frontend/web/src/features/settings/ui/SettingsPage.svelte (edit: remove card), ChatUsageAccessCard.svelte (move to features/usage/ui)
- Interface: card at the top of Usage page; same save action as before.
- Test: unit test for usage state load/save of the flag.
- Edge cases: settings GET fails: card shows error, toggle disabled.
- Verify: `npm run check && npm run test:unit` -> 0 errors, pass

### [x] T8. Raw error on-demand with approval

- Waits on: T6
- Read first: references/code-rules.md, references/ui-design-rules.md
- Files: chat_tool.rs (new tool `usage_error_detail{requestRef}`), dashboard_tools.rs (pause + resume), handlers.rs, frontend chat logic/state/ThreadPane (approve/deny UI), tests both sides
- Interface: when the model calls `usage_error_detail`, server ends the turn with frame `{"routrix":{"type":"approval","requestRef","token","provider","status"}}`. Client re-sends the same turn with `approveError: {token, allow: bool}`; server verifies token (HMAC, single-use, 5 min, session-bound), then returns the masked preview or a "denied" tool result and continues the loop.
- Test: server `approval_token_single_use`, `approval_token_expires`, `approval_wrong_request_rejected`, `raw_error_masks_seeded_secret`, `deny_continues_without_body`; frontend `approval frame shows buttons`, `approve resends with token`.
- Edge cases: flag turned off between pause and resume: reject; user closes pane: token expires unused.
- Verify: `cargo test ... approval` and `npm run test:unit` -> pass

### [x] T9. Docs and browser check

- Waits on: T5, T6, T7, T8
- Read first: references/ui-design-review.md
- Files: docs/privacy-firewall.md (edit)
- Interface: docs updated for stable aliases, live streaming, approval flow, toggle location. Run the app and check Usage card, attach button, chips, approval buttons on desktop and narrow width.
- Test: none: docs + manual check with screenshots
- Edge cases: none
- Verify: full `cargo test` and `npm run check && npm run test:unit` -> pass; screenshots reviewed

## Review focus

- Approval token forgery/replay: T8
- Streaming regression for chats without attach: T6

## Rulings (2026-12-28)

- Ruling: T5, T6 and T8 share server files (chat_tool.rs, dashboard_tools.rs), so they ship as one commit - tasks ran without git (macOS blocks it in the agent session) - cost if wrong: coarser history.
- Ruling: emails in error previews are masked by `mask_text` in every mode; docs follow the code, not the plan text.
- Ruling: browser check done on the Usage card and the Local Chat attach button (desktop). Chips and the approval card were not seen live: the scratch instance had no model. Narrow width was not checked.
- Note: the Usage Playwright suite fails on `$app/state` resolution, which was there before this plan.
- Live check (2026-12-28, real instance, combo "Fast"): toggle persists (`chatUsageAccess` false -> true via GET); attached chat streamed live tool chips (usage_breakdown, usage_stats, usage_request_details) and a correct answer (top model + "no failed requests"). Approval card not seen live because there were no failed requests; it is covered by unit and API tests only. The earlier one-off 502 did not repeat.
- Fix found during the check: Settings "Advanced JSON" save could reset `chatUsageAccess` from a stale tab (9e545fe).
- Follow-up live check (2026-12-28 09:0x, server restarted with 6966e08 + 6262240): status filter now finds the 70 stored 502s, and the model calls usage_error_detail. No approval card appears, by design: all 70 rows are stream disconnects with no stored `provider.response.body`, so the tool returns "no stored error body". A live card needs a real upstream 4xx/5xx that has a body; until one occurs, the card is covered by unit and API tests only.
- Fixes from these checks: integer args accept numeric strings (6966e08); empty-string args mean no filter (6262240). Narrow width (390px): Usage card and Attach button checked, OK.
- 502 in the first attached chat: not reproduced in 5 later chats and not stored in requestDetails (the request failed before it was logged). Cause unknown.
- Approval card verified live (2026-12-28 09:10): a temporary OpenAI connection with a fake key produced a stored 401 with a body; the attached chat showed "Show the model the stored error body of a openai request (status 401)? Secrets stay masked." with Allow/Deny; Deny resumed the turn. The temp connection was deleted after the test. After Deny the chip was lost; fixed so the resumed message keeps the paused turn's chips (rechecked live: chip shown, reply "denied ok").
- 502 root cause (2026-12-28): not from this plan. Console logs show the upstream provider "Weize Router" itself often answers HTTP 502 for combo "Fast" candidates (wz/deepseek-v4.1-flash, gpt-6.2-sol); the combo then tries the next one. When every candidate fails, `exhausted_candidates_response` (gateway/executor/candidates.rs) returns 502 "upstream request failed". No upstream response exists then, so nothing is written to requestDetails. The first attached chat hit a moment where all candidates failed; later chats fell through to a working candidate (gpt-5.6-luna).
