<!-- plan
status: in-progress
phase: 1 of 1
-->
# Plan: Playground can add privacy custom rules

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`. `Read first` paths are in that skill._

**Goal:** A user asks in Playground ("tambahin rule NPWP"); the assistant proposes a custom rule, the user sees the rule and a match test, and nothing is saved without Allow.
**Branch:** feat/privacy-playground-tools (user chose to stay on this branch, no new branch)
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Extend `privacy_update` with rule ops - reuses the signed token, CAS, TTL, nonce, approval card and resume path from privacy-playground-tools. Rejected: a separate `privacy_rule_update` tool (second approval kind, second card, same guardrails twice); a prefilled deep link to the Privacy page form (no write path, but the user still fills the form, which is the pain point).
**Assumptions:** A rule's action follows its category (no per-rule `ruleActions` from chat). NPWP reuses a fixed category (`nik` or `secret`); the model picks and says which. No in-place edit: edit = remove + add in one proposal. Only user rules can change, never built-in ones. All CODER native (agy/opencode often fail in this repo).
**Out of scope:** per-rule action overrides (`controls.ruleActions`); new categories; changing the 50-rule cap; editing rules from the Privacy page UI.
**Security:** (1) model output becomes a regex on every request (trust-boundary input): a too-broad rule could redact or block everything - covered by T1 (strict parse, empty-match reject, required no-match samples). (2) prompt injection asks the model to remove or disable a rule - covered by T1 (weakens flag) + T3 (red warning) + existing Allow gate. (3) token replay or tamper with rule ops - covered by T1 (existing token/CAS path, one new CAS test with a rule op).
**Created:** 2026-12-30 09:35 (WIB)
**Updated:** 2026-12-30 09:40 (WIB)

## Tasks

### [x] T1. Server rule ops in privacy_update

- Loaded: references/code-rules.md, references/code-rules-edge-cases.md (by coder); skills: none

- Waits on: none
- Read first: references/code-rules.md, references/code-rules-edge-cases.md
- Files: apps/server/src/features/privacy/chat_update.rs (edit), chat_update_rules.rs (new, if chat_update.rs passes ~300 lines), chat_update_tests.rs (edit)
- Interface: patch accepts `addRule {id, keywords, regex, category, enabled?, samples {match[1..5], noMatch[1..5]}}`, `setRuleEnabled {id, enabled}`, `removeRule {id}`; max 3 rule ops per proposal. `Change {field: String, before: String, after: String, weakens: bool}` (owned strings). Rule passes `parse_rule` + `PrivacyPolicy::from_value_checked` before a token is issued. Samples run through the same matcher as `/api/privacy/scan`; any miss = refusal with per-sample result, no token. Weakens: remove or disable = true; add or enable = false. Samples are not stored.
- Test: `add_rule_valid_issues_proposal`, `add_rule_bad_regex_refused`, `add_rule_missing_keyword_refused`, `add_rule_sample_miss_refused`, `add_rule_empty_match_regex_refused`, `add_rule_duplicate_id_refused`, `rule_op_on_builtin_refused`, `remove_rule_weakens`, `disable_rule_weakens`, `more_than_three_rule_ops_refused`, `add_rule_over_cap_refused`, `rule_op_cas_conflict_no_write`; update the old "customRules refused" test to "raw customRules key refused".
- Edge cases: regex matches empty string: refused; noMatch sample matches: refused; remove unknown id: refused; add + remove same id in one proposal: refused; raw `customRules` key: still refused (only ops allowed).
- Verify: `cargo test privacy::chat_update` -> all pass; `cargo clippy --all-targets` -> clean

### [x] T2. Tool schema, rule list, guide

- Loaded: references/code-rules.md (by coder); skills: none

- Waits on: T1
- Read first: references/code-rules.md
- Files: apps/server/src/features/privacy/chat_tool.rs (edit), chat_tool_tests.rs (edit), chat_guide.md (edit)
- Interface: `privacy_update` JSON schema gains the 3 ops. `privacy_settings` adds `customRules: [{id, category, enabled, keywords, regex}]` (user rules only). Guide: how to write a rule (keyword required, pick category, give samples), and "never say you will add or change something the tool refused".
- Test: `update_schema_lists_rule_ops`, `settings_lists_user_rules_only`, `guide_mentions_rule_samples_and_refusal_rule`
- Edge cases: zero user rules: empty list; built-in rules: not listed
- Verify: `cargo test privacy::chat_tool` -> all pass

### [x] T3. Approval card shows rules and samples

- Loaded: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md (by coder); skills: none

- Waits on: T1
- Read first: references/code-rules.md, references/ui-design.md, references/ui-design-rules.md
- Files: frontend/web/src/features/dashboard/logic/chat-privacy-pure.ts (edit), ui/PrivacyApprovalCard.svelte (edit), tests/chat-privacy-tool.test.ts (edit)
- Interface: approval frame `changes[]` items with `field: "customRules.<id>"` plus a `rule` object `{keywords, regex, category, samples:[{text, expected, matched}]}`; card shows the rule block and a sample table; red warning when `weakens`.
- Test: `renders rule change with samples`, `remove rule shows weakens warning`
- Edge cases: long regex: wraps, no overflow at 375 px; frame without `rule`: renders as before
- Verify: `npm run check` -> 0 errors; `npm run test:unit` -> 0 fail

### [x] T4. Docs

- Loaded: none (docs only); skills: none

- Waits on: T1, T2, T3
- Read first: none: docs only
- Files: docs/privacy-firewall.md (edit)
- Interface: Playground section gains rule ops, sample test, weakens rule, limits
- Test: none: docs
- Edge cases: none: docs
- Verify: `rg -n "addRule|removeRule" docs/privacy-firewall.md` -> matches

## Review focus

- A broad regex slipping through (empty match, no noMatch sample): covered by T1
- Remove/disable not flagged as weakening: covered by T1 + T3
- Model claims success after a refusal: covered by T2 (guide rule)
