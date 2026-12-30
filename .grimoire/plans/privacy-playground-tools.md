# Plan: Privacy tools in Playground (v2)

Status: in-progress (approved 2026-12-29)
Base branch: feat/privacy-page-revamp → new branch `feat/privacy-playground-tools`

## Goal
A layperson asks in Playground "what is this privacy setting for, how do I set it,
how do I use it?". The model answers with privacy tool calls. It can also change
the privacy settings, but only behind guardrails.

Pattern: the usage tools (`features/gateway/dashboard_tools.rs`,
`features/usage/chat_tool.rs`, `chat_approval.rs`).

## Facts checked (v2)
- Approval does not pause the stream. An `approval` frame ends the turn. The client
  resends to the same endpoint with `approveError:{token,allow}`, and
  `Turn::resume` continues (`dashboard_tools.rs:228-255`).
- The approval token is an HMAC over `requestRef|id|expires|nonce`, with a 300 s TTL
  and a single-use nonce (`chat_approval.rs`). It does NOT bind the tool args. The
  chat history is client-trusted.
- Settings have no version or etag. Saves are last-writer-wins
  (`settings/repo.rs:232-266`). Validation: `validate_settings_patch` + strict parse.
  After a save: `state.invalidate_privacy_policy()`.
- Enums: mode `off|log_only|redact|block`; action `log_only|redact|block`;
  `onGuardFailure` `fail_closed|fail_open`; 9 categories.
- Frontend: `npm run check`, `npm run test:unit` (a new test file must be added to the
  file list in package.json), `npm run test:e2e`.

## Decisions
- Scope: read + update. Gate: global setting `chatPrivacyAccess` (default false)
  + an "Attach privacy" toggle per pane. The request flag is `attachPrivacy`.
- Read tools: `privacy_guide(topic?)` and `privacy_settings()`. The settings tool
  returns counts only for customRules, allowlist, and disabledRules. Patterns and
  literals are never sent to the provider.
- Guide text: one curated file `apps/server/src/features/privacy/chat_guide.md`
  (`include_str!`), written from docs/privacy-firewall.md and the UI copy.
  Accepted drift risk: the docs point to this file.
- Release in stages: T1–T2 already give a working read-only feature. Update
  comes in T3–T4.

## Guardrails for privacy_update
1. The proposal tool never writes. `privacy_update` in `run_call` only validates and
   builds the proposal, then emits an `approval` frame (kind `privacy`) and ends the turn.
2. A new signed token (`privacy_approval`) with the same HMAC key, 300 s TTL, and
   single-use nonce. The token embeds the exact patch plus a hash of the
   `privacyFirewall` it was based on. The client cannot swap the args after Allow.
3. A field whitelist: `mode`, `categories.<id>.action`, `onGuardFailure`. Other keys are
   rejected with "change this on the Privacy page".
4. `mode: off` from chat is rejected.
5. The server computes the diff (before → after) and puts it in the frame. Weakening is
   flagged: the order is off<log_only<redact<block, and fail_open weakens fail_closed.
   The card shows a red warning.
6. CAS on Allow: a new repo fn checks the base hash and applies the patch in one
   SQLite transaction, with the same validation as PATCH. Mismatch → "settings
   changed, ask again". After a save: `invalidate_privacy_policy()`.
7. Only 1 proposal per round. A second `privacy_update` in the same round is rejected.
8. Deny or an expired token → no write, and the model is told the result.

## Tasks

### [x] T1: Server setting + read tools
- Loaded: code-rules.md, plan-execute.md (earlier); skills: grimoire
- Ruling: chatPrivacyAccess default also added in shared/storage/json_preserve.rs (where chatUsageAccess default lives) - mirrors existing pattern - low cost if wrong (2026-12-29)
- CODER: native
- Files: `apps/server/src/features/settings/repo.rs`, new
  `apps/server/src/features/privacy/chat_tool.rs`, `chat_tool_tests.rs`,
  `chat_guide.md`, the privacy `mod.rs`.
- Acceptance: `chatPrivacyAccess` validates as a boolean, default false. Output of
  `privacy_settings` has no pattern or allowlist text (test with a seeded secret
  literal). Unknown tool names are rejected. `cargo test` passes.

### [x] T2: Server wiring for the read tools
- Loaded: code-rules.md (earlier); skills: grimoire
- Ruling: usage status frames keep no `source`; privacy frames add `source:"privacy"` - backward compatible - T4 treats missing source as usage (2026-12-29)
- CODER: native
- Files: `features/gateway/dashboard_tools.rs`, `features/gateway/handlers.rs`,
  new `api_tests/dashboard_privacy_tool_tests.rs`.
- Acceptance: strip `attachPrivacy`. Flag off or setting off → no privacy tools.
  Both on → the tools are offered. Usage + privacy together work. Status frame
  has `source: "privacy"`. The existing usage tests still pass.

### [x] T3: Server privacy_update + guardrails
- CODER: native
- Files: `features/privacy/chat_update.rs` (+ tests), `chat_approval.rs`
  (privacy token), `dashboard_tools.rs` (+ `stream.rs`) for the proposal frame and
  the resume path `approvePrivacy:{token,allow}`, and `settings/repo.rs` (CAS fn).
- Also (from T2 review): make TOOLS_UNSUPPORTED_NOTICE / ROUND_LIMIT_NOTICE / ROUND_TOO_LARGE wording neutral (not "usage" only), and split dashboard_tools.rs (~410 lines) by job while adding the resume path.
- Acceptance: one test per guardrail 1–8. These cover: a whitelist reject, a
  mode off reject, the weakens flag, a CAS conflict, a tampered token, a reused
  nonce, an expired token, Deny = no write, a strict parse failure, and 2 proposals
  in one round.

### [x] T4: Frontend Playground
- CODER: native
- Files: `dashboard/logic/chat-pure.ts`, `chat.ts`, `state/chat-state.svelte.ts`,
  `ui/ChatComposer.svelte`, `ui/ChatThreadPane.svelte`, new
  `tests/chat-privacy-tool.test.ts` (+ add it to `test:unit` in package.json).
- Acceptance: the "Attach privacy" toggle is disabled with a "Turn on in Privacy" link
  when the setting is off. A "Read privacy · N calls" card. An approval card with the
  diff and the red weakens warning; Allow/Deny resends `approvePrivacy`.
  `npm run check` + `npm run test:unit` pass.

### [ ] T5: Privacy page + docs
- CODER: native
- Files: new `features/privacy/ui/ChatPrivacyAccessCard.svelte`,
  `PrivacyPage.svelte`, `docs/privacy-firewall.md`.
- Acceptance: the "Playground access" switch saves `chatPrivacyAccess`. An "Ask in
  Playground" link. The page reloads the settings when it is opened again after a
  change. A docs section on the tools and guardrails. The privacy e2e specs pass.

## Test command (after the last task)
`cargo test` (apps/server) + `npm run check && npm run test:unit && npm run test:e2e`
(frontend/web).
