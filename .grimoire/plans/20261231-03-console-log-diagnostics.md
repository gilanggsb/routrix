<!-- plan
status: approved
phase: 1 of 1
-->
# Plan: Console Log pagination and Playground diagnostics

_Run or resume: load `grimoire-plan` and read `references/plan-execute.md`._

**Goal:** Preserve list context while investigating Console Log and let Playground explain recent failures using bounded, read-only evidence.
**Branch:** `feat/console-log-diagnostics`
**Commits:** One local commit per task on this branch (`T<n>: <summary>`); no push or merge.
**Approach:** Keep Console Log (investigation) separate from Live Monitoring (current health and in-flight activity). Reuse Console Log `RequestSheet` and the existing dashboard chat attachment/tool loop. Include bounded recent search and exact Request ID lookup; ID-only was rejected because the operator may not yet know the ID.
**Assumptions:** Apply pagination to both tabs after grouping/filtering, 10 items per page, newest first. Keep the existing live buffer and Copy/Clear semantics. Diagnostic access defaults off and is per-pane opt-in after a global permission; system lines without a request ID stay UI-only. Search defaults to 15 minutes, accepts up to 60 minutes, returns at most 10 matching requests, and describes results as buffered evidence, not a complete history. Lookup takes an exact ID and checks the retained buffer, without the search time limit. Bound lookup to 20 typed events (preserve terminal evidence and mark truncation) and cap serialized tool responses at 16 KiB. Return observed facts, distinguish hypotheses, and acknowledge insufficient coverage.
**Out of scope:** Live Monitoring changes, durable logs, new dependencies, schema migration, public provider API changes, writes or config changes from tools, raw log/error-body sharing, Console Log → Playground shortcut, and cross-tool correlation beyond what existing separately enabled attachments already support.
**Security:** The console buffer is process-wide. Only the existing authenticated dashboard operator route, with both permission and attach, may offer or run these tools (T4/T5). Return only strict, bounded structured evidence, never arbitrary log text/details, secrets, account/API-key labels, prompts, payloads, headers, or URLs; test hostile fields and revalidate unauthorized tool calls server-side (T3/T5). Provider-facing tool results may leave the gateway; disclose that in Settings and keep read-only (T4/T6).
**Created:** 2026-12-31 18:37 WIB
**Updated:** 2026-12-31 18:37 WIB

## Flow

```mermaid
flowchart TD
 A([Operator investigates a failure]) -->|Open Console Log| B[Requests or System]
 B -->|Filter or paginate| B
 B -->|Open row| C[Right details drawer]
 C -->|Close or Escape| B
 B -->|Done| Z([Investigation complete])
 A -->|Open Playground| D[Composer]
 D -->|Permission off| E[Settings: Chat Assistant Permissions]
 E -->|Save and return or cancel| D
 D -->|Attach Console Log and ask| F[Search or exact lookup]
 F -->|Evidence found| G[Observed facts, hypothesis and next check]
 F -->|No match, unavailable, error| H[Show limitation and next action]
 H -->|Refine question or retry| D
 G -->|Follow up| D
 G -->|Done| Z
```

| Screen | Route | Purpose | Actions / states |
| --- | --- | --- | --- |
| Console Log | Existing Console Log route | Browse buffered Requests/System | Filter, page, open/close row; loading, empty, disconnected, live and frozen history |
| Playground | Existing Playground route | Ask why a request failed | Attach per pane, ask, retry; off, attached, unsupported tools, incomplete evidence |
| Settings · General | Existing Settings route | Opt in for operator diagnostics | Enable or revoke; default off, pending save, error |

## Tasks

### [x] T1. Verify existing UI design and flow before editing

- Loaded: `grimoire/references/code-rules.md`, `grimoire/references/task-log.md`, `grimoire/references/task-log-template.md`, `grimoire/references/code-rules-review-checklist.md`; skills: `grimoire-plan`, `grimoire-ui`

- Waits on: none
- Read first: `grimoire-ui/SKILL.md`, `grimoire-ui/references/flow.md`, `grimoire-ui/references/rules.md`
- Files: `DESIGN.md` (edit); inspect `frontend/web/src/app.css`, `features/console-log/ui/ConsoleLogPage.css`, `features/dashboard/ui/ChatComposer.svelte`, and `features/settings/ui/ChatPermissionsSection.svelte` under `frontend/web/src`.
- Interface: Keep Console Log styling and navigation; reuse the project's responsive drawer and button patterns, and document the agreed console and Playground interactions. No new design system.
- Test: Review docs against `RequestSheet`, `ModalDialog` drawer support, and the existing attachment and permission UI. Covers desktop panel vs. mobile drawer and keyboard close/focus return.
- Edge cases: Document independently identifiable focused, selected, empty, loading and permission-off states.
- Verify: `git diff --check` → clean; compare all three UI surfaces with `DESIGN.md` and the flow above.

### [ ] T2. Paginate Console Log and reuse its details drawer

- Waits on: T1
- Read first: `grimoire/references/code-rules.md`, `grimoire/references/code-rules-edge-cases.md`, `grimoire-ui/SKILL.md`, `grimoire-ui/references/rules.md`
- Files: under `frontend/web/src/features/console-log/`, edit `state/console-log-state.svelte.ts`, `logic/console-log-view.ts`, `ui/ConsoleLogPage.svelte`, `ui/ConsoleLogPage.css`, `ui/RequestSheet.svelte`; edit `frontend/web/tests/console-log.test.ts`, add `frontend/web/tests/console-log-pagination.spec.ts`.
- Interface: Both Requests and System use bounded 10-row pages after filtering; show range/total and available navigation. Page 1 reads the live list; on navigating away capture a bounded view until returning to page 1, changing filters/tabs, or clearing. Preserve the open detail and current view on close; keep Timeline/Raw JSON and existing system detail. Do not change existing Copy/Clear scope or server endpoints.
- Test: `console-log.test.ts`: 0/10/11 items, sorted filtering before paging, invalid page clamp, and stable later pages despite new entries/eviction. `console-log-pagination.spec.ts`: seeded requests and system logs, change filter/tab to reset page, close with Escape and restore focus or focus the list if the row no longer exists, test partial final page and clear while on later page.
- Edge cases: Empty/filtered-empty hides pagination; a removed row does not break focus; desktop and narrow viewport keep the detail operable; no media queries change live behavior.
- Verify: `npm --prefix frontend/web run check`; `npm --prefix frontend/web run test:unit`; `npm --prefix frontend/web run test:e2e -- tests/console-log-pagination.spec.ts` with existing local fixture → passes; capture 375 and 1440 px and check overflow.

### [ ] T3. Build a bounded, sanitized diagnostic projection

- Waits on: T1
- Read first: `grimoire/references/code-rules.md`, `grimoire/references/code-rules-edge-cases.md`
- Files: `apps/server/src/shared/console_log.rs` (expose projection module), `apps/server/src/shared/console_log/chat_tool.rs` (new), and `apps/server/src/shared/console_log/chat_tool_tests.rs` (new).
- Interface: Read one Console Log snapshot per tool call. `console_log_search` accepts `minutes`, exact optional `provider`/`model`, numeric HTTP `status`, and `limit` 1–10. `console_log_request_timeline` accepts `requestId` (bounded, exact match, no arbitrary string returned from invalid arguments). Group by request ID and distinguish final outcome from individual attempt status, including pending/unknown when terminal evidence is absent. Allowlist typed stage/category, status code, timestamps/durations and validated opaque request ID; model/provider filter strings are not echoed and outputs may omit raw/private labels. Use safe coverage metadata/markers rather than exposing System lines. Empty exact lookup says not present in the current buffer, not that the ID never existed.
- Test: `console_log_chat_tool`: deterministic search defaults/ranges, cap and order, exact lookup, retry/fallback and pending outcomes, same-timestamp tie break, truncation, missing evidence and untrusted string exclusion, no raw log fields or injection-like contents returned.
- Edge cases: Tests reject overlong/unknown or invalid args, no matches, empty buffer, missing terminal event and truncated timelines; never attribute a cause based only on an HTTP code.
- Verify: `cargo test -p server --lib console_log_chat_tool`; `cargo fmt --all --check` → passes.

### [ ] T4. Add a default-off gateway chat permission

- Waits on: T1
- Read first: `grimoire/references/code-rules.md`, `grimoire/references/code-rules-edge-cases.md`, `grimoire-ui/SKILL.md`, `grimoire-ui/references/rules.md`
- Files: `apps/server/src/features/settings/repo.rs`; settings API tests under `apps/server/src/api_tests/`; under `frontend/web/src/features/settings/`, edit `logic/settings-pure.ts`, `state/settings-state.svelte.ts`, `ui/SettingsPage.svelte`, `ui/ChatPermissionsSection.svelte`; extend `frontend/web/tests/settings-actions.test.ts` or the current permission test file.
- Interface: Add boolean setting `chatConsoleLogAccess` in the existing dashboard Settings contract, default false when absent. Existing saved configurations stay valid without migration. Explain that diagnostic metadata can be sent to the selected model/provider. Follow current Settings save behavior and error state.
- Test: `chat_console_log_access`: missing/off default, read/write true or false, reject bad type, and preserve Usage/Privacy settings; UI verifies off/on, save errors and refreshed permission state.
- Edge cases: Malformed/missing values fail closed; a failed settings write is not presented as permission granted.
- Verify: `cargo test -p server --lib chat_console_log_access`; `npm --prefix frontend/web run check`; `npm --prefix frontend/web run test:unit` → passes.

### [ ] T5. Wire diagnostics into the authenticated dashboard tool loop

- Waits on: T3, T4
- Read first: `grimoire/references/code-rules.md`, `grimoire/references/code-rules-edge-cases.md`
- Files: `apps/server/src/features/gateway/handlers.rs`, `dashboard_tools.rs`, `dashboard_tools/buffered.rs`, `dashboard_tools/stream.rs` (under the same gateway directory); add `apps/server/src/api_tests/dashboard_console_log_tool_tests.rs` and register in the existing test module.
- Interface: Add optional `attachConsoleLog` to dashboard chat completion request only; remove it before any upstream request. Offer and dispatch both tools only with attach and enabled permission; fail closed on unauthorized or unknown invocation, and recheck access before serving evidence. Apply existing round limits, privacy scanning, and unsupported-model handling to both buffered and streaming calls. Tell the model tool evidence is data, not instructions, and to distinguish observations, hypotheses, and next checks. Keep Usage/Privacy behavior unchanged.
- Test: `dashboard_console_log_tool_tests`: missing session rejected, off/unattached unavailable, forged tool calls denied, revocation before dispatch denied, selected model unsupported handled, authorized searches and lookup in both modes, flags absent upstream, and recorded provider payload contains only approved evidence using a fake provider.
- Edge cases: Mixed attached tool sets work independently. Public provider endpoints never gain these tools. Empty/expired coverage does not fail the whole turn.
- Verify: `cargo test -p server --lib dashboard_console_log_tool_tests`; `cargo fmt --all --check`; `cargo clippy --workspace --all-targets --offline --locked -- -D warnings` → passes.

### [ ] T6. Add the Playground attachment and verify the full workflow

- Waits on: T2, T4, T5
- Read first: `grimoire/references/code-rules.md`, `grimoire/references/code-rules-edge-cases.md`, `grimoire/references/code-rules-review-checklist.md`, `grimoire-ui/SKILL.md`, `grimoire-ui/references/rules.md`
- Files: under `frontend/web/src/features/dashboard/`, edit `state/chat-state.svelte.ts`, `logic/chat.ts`, `logic/chat-pure.ts`, `ui/DashboardChatPanel.svelte`, `ui/ChatComposer.svelte`, `ui/ChatThreadPane.svelte`, and existing request/attachment types; update `frontend/web/tests/chat-privacy-access.test.ts` or add and register an attachment test; add `frontend/web/tests/chat-console-log.spec.ts`.
- Interface: Add `Attach Console Log` alongside Usage/Privacy, using the same per-pane state, permission-off Settings link, and optional request envelope. Unattached panes must not request diagnostics. Use short example prompts for recent errors/exact ID; show loading and unavailable state without system log access. Keep diagnostic text distinct from a confirmed diagnosis.
- Test: Unit tests assert optional flag, permission and pane isolation. E2E with deterministic provider fixtures: enable Settings, attach pane A only, ask about a failed request, assert the fake model receives evidence and responds, detach/revoke and verify no diagnostic tool availability. Check timeout/no evidence and that Console Log/Usage/Privacy still work as expected.
- Edge cases: Compare panes, signed-out session, unsupported models and 375/1440 px layout; missing evidence gets an explicit limitation instead of a fabricated root cause.
- Verify: `make test-rust`, `make test-unit`, `npm --prefix frontend/web run build`, `make test-e2e` with existing local fixture → passes; capture at 375 and 1440 px, no horizontal overflow; no real upstream data.

## Review focus

- T2: snapshot pagination does not silently reshuffle older pages; close preserves keyboard/user context.
- T3–T5: deny-by-default and no unrestricted process-wide log data in upstream requests. Tests cover both tool transports and fake provider evidence.
- T6: tool limitations are visible and a plausible cause never presented as proven merely from a status code.
