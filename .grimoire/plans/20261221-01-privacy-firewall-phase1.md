<!-- plan
status: done
phase: 1 of 5
-->
# Plan: Privacy firewall phase 1 (detection, log_only and block)

_Run or resume: read `references/plan-execute.md`._

**Goal:** Detect secrets and personal data in every inference request and either record them (`log_only`) or reject the request (`block`), with no values stored anywhere, as the base for reversible redaction in phase 2.
**Branch:** feat/privacy-firewall-phase1
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Detection first (roadmap order B in `docs/privacy-firewall.md`) - ships value early and collects false-positive data from real traffic before anything is rewritten. Rejected: reversible redaction in phase 1 (largest risk, slowest first release).
**Assumptions:** Block response is HTTP 400 `{"error":"sensitive data blocked","code":"privacy_blocked","types":[...]}`; phase 1 categories are EMAIL, PHONE, NIK, CARD, IP, and Routrix credentials; Betterleaks catalog waits for phase 3; global policy lives in the `settings` JSON under `privacyFirewall`, no migration; policy is cached in `ProductionState` and invalidated on settings patch and restore/import (today nothing caches settings and the gateway does not read them); provider credentials are matched from the connections that `load_active_connections_decrypted` already loads per request, so no credential cache is added; Routrix keys are matched by format `sk-` + 3x12 hex, then confirmed by `gateway_key_hash` lookup, because only hashes are stored; masking in error previews is irreversible `[REDACTED:<category>]`; placeholder format is decided at the start of phase 2.
**Decided with user (grill 2026-12-21):** default `log_only` for existing and new installs; persistent warning in the Settings card while mode is not `off`, plus a confirmation dialog when the mode changes; Settings card for phase 1, Privacy page in phase 4; Routrix credentials default `log_only`, the “Recommended” preset sets them to `block`; deps `regex`, `aho-corasick`, `proptest` (dev) approved; both pre-existing bugs fixed here (T6, T7); CODER agy for every task, chosen by the user knowing agy hung on 3 of 4 Rust tasks on 2026-12-15 (any AGY_FAILED stops the pipeline for a user decision); after T1 failed, the user moved T2-T7 to native and kept agy for T8; agy log watched in a Herdr pane via `~/.claude/bin/coder-watch.sh` with `RUN_WATCH=herdr`.
**Out of scope:** redaction and restore (phase 2), Betterleaks catalog, heuristic, custom rules (phase 3), per-key policy, migration v8, Privacy page, aggregate tables (phase 4), NER (phase 5).
**Security:** values leak into DB or logs: covered by T5, T6; decrypted provider credentials outlive the request or get logged: covered by T3; regex cost on hostile input: covered by T2 (linear-time `regex`, size limit, 1 MB benchmark).
**Next phase:** .grimoire/plans/20261221-02-privacy-firewall-phase2.md
**Created:** 2026-12-21 10:32 (+07:00)
**Updated:** 2026-12-21 14:18 (+07:00)

## Tasks

### [x] T1. Parse once, render per candidate (CODER: native, after AGY_FAILED)

- Waits on: none
- Files: `features/gateway/translate/mod.rs`, `executor.rs`, `executor_io.rs` (edit)
- Interface: `execute_gateway_chat` calls `parse_request` once and keeps `NormalizedChatRequest` in `ExecutionContext`; `validate_chat_request` reuses that result; `build_upstream_request(.., normalized: &NormalizedChatRequest, ..)` calls `render_request` with the candidate model. `translate_request` stays for other callers.
- Test: `render_from_normalized_matches_translate_request`: for the existing OpenAI/Claude/Responses fixture matrix, new path output equals old `translate_request` output.
- Edge cases: failover to a second candidate: same normalized request, model replaced per candidate; invalid payload: same error code and message as today.
- Verify: `make test-rust` -> all pass, including `gateway_fallback_tests`

### [x] T2. Privacy module: text walker and PII detectors (CODER: native)

- Waits on: T1
- Files: `apps/server/Cargo.toml`, `Cargo.lock`, `features/privacy/{mod,types,walk,pii}.rs` (new), `features/privacy/tests.rs` (new), `features/mod.rs` (edit)
- Interface: `scan_request(req: &NormalizedChatRequest, detectors: &Detectors) -> Vec<Finding>`; `Finding { category: Category, rule_id: &'static str, field: FieldPath, range: Range<usize> }`. Walker covers `system`, message `content`, `reasoning_content`, tool call `id`/`name`/`arguments` (JSON parsed, strings scanned decoded; invalid JSON scanned as text), tool `name`/`description`, and `parameters` recursively.
- Test: table tests per category with fake data (valid and invalid NIK dates and province codes, Luhn pass and fail, phone with spaces/dots/hyphens, `example.com` skipped, loopback and version strings skipped); `proptest` that random text with one planted value yields exactly one finding at the right range; PEM-like value inside tool JSON with `\n` is found.
- Edge cases: empty request: no findings; multibyte UTF-8 around a value: range on char boundaries; same value twice: two findings; 1 MB input: scan under 50 ms in a `#[ignore]` bench test.
- Verify: `cargo test -p server privacy` -> pass; `cargo deny check` -> pass

### [x] T3. Routrix credential detector (CODER: native)

- Waits on: T2
- Files: `features/privacy/known.rs` (new), `features/models/candidate_repo.rs`, `features/keys/repo.rs`, `apps/server/Cargo.toml`, `Cargo.lock` (edit: add `aho-corasick`, moved from T2)
- Interface: `KnownCredentials::from_connections(&[DecryptedConnection]) -> KnownCredentials` (per-request Aho-Corasick over secret values of 12+ chars, dropped with the request, values wiped on drop with `zeroize_bytes`); `keys::repo::api_key_hash_exists(db, hash) -> Result<bool>` for `sk-` 3x12 hex candidates. Rule id `routrix-known-credential`, category `secret`.
- Test: active provider key in a tool result: one finding; inactive connection key: none; value under 12 chars: none; `sk-` key whose hash exists: finding; well-formed `sk-` key not in DB: none.
- Edge cases: no connections: detector is empty and costs nothing; secret field names follow `json_secrets::is_sensitive_field`.
- Verify: `cargo test -p server privacy::known` -> pass; grep of test log output shows no planted value

### [x] T4. Global policy in settings with cache (CODER: native)

- Waits on: T2
- Files: `features/privacy/policy.rs` (new), `shared/http/state.rs`, `features/settings/{repo,handlers}.rs`, settings import/restore path (edit)
- Interface: `PrivacyPolicy { mode: Mode, categories: HashMap<Category, Action> }`, `Mode = off | log_only | block`; `PrivacyPolicy::default()` = `log_only` everywhere; `PrivacyPolicy::recommended()` = credentials `block`, rest `log_only`. `state.privacy_policy() -> Arc<PrivacyPolicy>`, invalidated after a successful PATCH or restore. PATCH validates the `privacyFirewall` shape.
- Test: missing key returns default; corrupt stored JSON returns default and logs one console warning; PATCH with unknown mode returns 400; PATCH then `privacy_policy()` returns the new value without restart; `GET /api/settings` includes `privacyFirewall`.
- Edge cases: category not in the map falls back to `mode`; `off` overrides categories.
- Verify: `make test-rust` -> pass

### [x] T5. Executor integration and request detail records (CODER: native)

- Waits on: T1, T3, T4
- Files: `features/gateway/{executor,executor_io,streaming}.rs`, `features/privacy/mod.rs` (edit)
- Interface: after candidate resolution, `off` skips; otherwise scan (bodies over 256 KB in `spawn_blocking`). `block` with a matching finding returns the 400 above and records a client-error detail; `log_only` forwards the original. `requestDetails.data.privacy = { mode, findings: {"<category>:<rule>": n}, blocked, scanMs }` on success, stream, client error, and block. One Console Log line per request with findings.
- Test (api_tests with `spawn_http_script_server`): `log_only` upstream body equals the client body after render and detail has counts; `block` returns 400 with types and upstream receives zero requests; `off` has no `privacy` object; a full DB dump contains none of the planted values in every mode.
- Edge cases: Local Chat without key uses global policy; stream client disconnect still records the privacy object; findings only in `log_only` categories never block.
- Verify: `make test-rust` -> pass

### [x] T6. Scrub provider error previews with the detectors (CODER: native)

- Waits on: T5
- Files: `features/gateway/executor_io.rs` (`collect_error_body_preview`), `features/privacy/mod.rs` (edit)
- Interface: `mask_text(text: &str, detectors) -> String` replaces findings with `[REDACTED:<category>]`, applied after the existing bearer/`sk-` scrub, before the 4096-byte cut.
- Test: upstream 400 body echoing an email, NIK, and a provider key stores a preview with none of them; a value split by the 4096 cut is not stored partly.
- Edge cases: policy `off` still masks previews (storage hygiene, not traffic); non-UTF-8 body keeps today's behavior.
- Verify: `make test-rust` -> pass

### [x] T7. Keep tool_calls in the OpenAI Chat stream fallback (CODER: native)

- Waits on: none
- Files: `features/gateway/translate/sse_to_client.rs`, translate tests (edit)
- Interface: `render_json_as_sse_frames` OpenAI Chat branch emits `delta.tool_calls` (index, id, type, function name, arguments) and `finish_reason: "tool_calls"`.
- Test: `openai_stream_fallback_emits_tool_calls`: non-SSE upstream JSON with two tool calls and a stream client yields frames that aggregate back to the same calls.
- Edge cases: text plus tool calls: both emitted in order; no tool calls: output unchanged from today.
- Verify: `make test-rust` -> pass

### [x] T8. Settings card, dialog, warning, Usage badge (CODER: agy)

- Waits on: T4, T5
- Files: `DESIGN.md` (read), `features/settings/ui/PrivacyFirewallCard.svelte` (new), `features/settings/logic/privacy-pure.ts` (new), `SettingsPage.svelte`, `settings-api.ts`, `settings-state.svelte.ts`, Usage request-details row, `tests/feature-logic.test.ts` (edit)
- Interface: card with mode select, per-category select (`log_only`/`block`), “Recommended” preset button; persistent warning while mode is not `off`; confirmation dialog on any mode change (stronger copy for `block`); Usage request-detail badge with finding count.
- Test: pure logic tests for preset, payload build, and warning visibility; dialog cancel keeps the old mode.
- Edge cases: save fails: old value shown with an error; detail without `privacy`: no badge; 390 px viewport: no horizontal overflow.
- Verify: `npm run test:unit`, `npm run check`, `npm run build` in `frontend/web` -> pass

### [x] T9. Close Rust review notes (CODER: native)

- Waits on: T5, T6
- Files: `features/gateway/executor.rs`, `features/gateway/executor_io.rs`, `features/privacy/mod.rs`, `api_tests/privacy_gateway_tests.rs` (edit)
- Interface: the inline scan path maps a panic to the same 502 as the `spawn_blocking` path; error previews never keep a partial value at the read tail, even when masking makes the text shorter than the cut.
- Test: inline scan panic returns 502 and records no values; Local Chat without `apiKeyId` follows the global policy (`block` returns 400, upstream gets nothing); an email that crosses byte 4096 exactly is not stored partly; a multibyte character at the cut keeps valid UTF-8; 8 KiB+ of masked values does not expose a partial value at the tail.
- Edge cases: none: covered by the tests above.
- Verify: `make test-rust` -> pass

### [x] T10. Usage badge colors and real browser check (CODER: native, after agy DENIED on Playwright)

- Waits on: T8
- Files: `features/usage/ui/RequestDetailsPanel.svelte`, `features/settings/ui/PrivacyFirewallCard.svelte` (edit), a Playwright spec next to the existing ones (new)
- Interface: badge tones follow `DESIGN.md` semantics: `off` neutral, `log_only` info or warning tone, `block` danger tone, blocked request danger.
- Test: Playwright spec opens Settings and a request detail with a `privacy` object at 390 and 1440 px and asserts `scrollWidth === clientWidth`; screenshots saved with `testInfo.outputPath`.
- Edge cases: detail without `privacy`: no badge.
- Verify: `npm run test:unit`, `npm run check`, `npm run build`, and the new Playwright spec -> pass

## Review focus

- A planted value reaches the DB, a log, or the block response: T5, T6
- Parse-once refactor changes upstream bodies: T1
- Decrypted credentials logged or kept after the request: T3

## Later phases

- Phase 2: reversible redaction (placeholders, `RedactionMap`, restorer for JSON and SSE, guards, round-trip tests)
- Phase 3: Betterleaks catalog, tokenizer filters, key-shape heuristic, custom rules, per-message cache
- Phase 4: per-key policy (schema v8), Privacy page with 4 tabs, aggregate tables, retention job
- Phase 5: optional NER and tuning
