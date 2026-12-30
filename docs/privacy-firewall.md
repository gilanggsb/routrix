# Routrix privacy firewall design

Dec 21, 2026 · @Gilang

Routrix can act as a privacy firewall with a single redaction point. Every inference request is already converted to `NormalizedChatRequest` before it is rendered to the provider format, so detection and placeholder replacement go there, and the original values are restored on the response path (JSON and SSE). Phases 1 and 2 use custom Indonesian personal-data patterns and the credentials Routrix knows. Phase 3a adds a key-shape heuristic and custom rules. Phase 3b adds the Betterleaks secret catalog (509 rules). All of it runs inside the Rust binary, with about 4 ms per 100 KB prompt in a release build (see Performance).

This document refers to branch `development` at commit `d75ffba`.

## Goals and non-goals

Goals:

- Secrets (API keys, tokens, private keys, connection strings) and personal data (email, Indonesian phone numbers, NIK, card numbers) do not reach the AI provider in their original form.
- Clients do not change. Responses carry the original values, including in tool call arguments, so agents such as Claude Code or Codex still run commands with the correct values.
- Sensitive values are never written to disk, logs, usage tables, or request details.
- Low overhead, still a single binary, no required sidecar.

Non-goals:

- This is not perfect DLP. Pattern-based detection will miss some values, mainly person names and addresses. Optional NER (phase 5, see Names and addresses) covers part of them, and it is off by default.
- No redaction of images or files. Images are forwarded to providers. The firewall scans the text next to images, but never pixels or base64. Whether to block images under the firewall is an open item.
- No protection for data sent before the feature is turned on.

## Market comparison

Open-source tools that redact data before it reaches an LLM, sorted by GitHub stars (checked Dec 21, 2026). Sentiment comes from GitHub issues and docs, because no relevant HN or Reddit threads were found.

| Tool | Stars | How it works | Reversible | Notes |
| --- | --- | --- | --- | --- |
| LangChain `PIIMiddleware` | 151k | Built-in types (email, card, IP, URL) and custom patterns; block, redact, mask, hash | No | Output check is off by default |
| LiteLLM (Presidio guardrail) | 65.4k | Presidio; `pre_call`, `during_call`, `logging_only` modes | Yes (`output_parse_pii`) | Unmask broke on the native Anthropic path, streaming and non-streaming (issue #22821, closed) |
| LlamaIndex (PII postprocessor) | 53.3k | HF NER, LLM, or Presidio | Yes, mapping in node metadata | NER is weak on highly sensitive content |
| Kong `ai-sanitizer` | 44.5k | Separate NLP service plus custom regex | Request and response | Enterprise only |
| gitleaks | 32.0k | Regex and entropy | Not applicable (secrets) | Security patches only; the author moved to Betterleaks |
| TruffleHog | 30.3k | 700+ detectors with live verification | No | AGPL |
| Portkey gateway | 13.5k | 40+ guardrails | Not stated | PII redaction is Enterprise only |
| Presidio | 12.4k | Regex, spaCy NER, checksums | Depends on the anonymizer | FAQ admits false positives; digit strings are often tagged as phone numbers |
| NeMo Guardrails | 7.7k | Detect or mask on input, output, and retrieved content | Not stated | `stream_first` option: low latency versus check before send |
| LLM Guard | 3.2k | Anonymize and Deanonymize pair | Yes | Archived Jul 9, 2026 |

Cloudflare AI Gateway is left out: it is not open source, and its DLP only flags or blocks, it does not redact.

Patterns:

- **Most wanted features:** reversible masking, custom rules and allowlists, and a log-only mode separate from the request path. This design has all three (`Restorer`, `allowlist`, `log_only`).
- **Most common complaints:** false positives, streaming unmask bugs, PII features behind a paywall, and abandoned projects.
- **Routrix position:** open-source reversible redaction, a single Rust binary with no Python sidecar, and Indonesian personal-data patterns (NIK, +62 phone numbers). Large competitors put this feature in Enterprise editions or depend on Presidio with 1 GiB of RAM or more.

## Integration points in the code

Facts from the current code:

- All inference routes (`/v1/chat/completions`, `/v1/messages`, `/v1/responses`, `/v1/responses/compact`, the `/api/v1/*` aliases, and the dashboard Playground) end in `execute_gateway_chat` (`features/gateway/executor.rs`).
- `build_upstream_request` (`executor_io.rs`) calls `translate_request` for each candidate. That function always runs `parse_request` and then `render_request`, even when the client format matches the provider format. So all outgoing text comes from `NormalizedChatRequest` fields: `system`, `messages[].content`, `reasoning_content`, `tool_calls[].arguments`, and `tools[].description` / `parameters`.
- Non-streaming responses go through `decode_non_streaming_response`, which calls `translate_response`, or `aggregate_sse_to_client_json` when upstream sends SSE.
- Streaming responses go through `stream_gateway_response`, then `relay_upstream_chunks`, `emit_translated_sse_frames`, and `translate_sse_event`. When the upstream format matches the client, frames pass through unchanged. When upstream does not send SSE but the client asked for a stream, `finalize_stream_tail` renders the JSON as frames through `render_json_as_sse_frames`.
- Request details in the database only store the model and headers (`record_success_usage`, `record_stream_usage`), not prompt content. The firewall must keep this property.
- `scrub_inline_error_secrets` in `shared/security/redaction.rs` already masks `Bearer` and `sk-*` in error bodies. It is for logs, not prompts, so it is not reused as a detector.
- `/v1/messages/count_tokens` is a local estimate and `/v1/web/fetch` does not touch an AI provider, so both are out of scope.

Proposed changes:

| Location | Change |
| --- | --- |
| `translate/mod.rs` | Split `translate_request` so the executor can call `parse_request` and `render_request` separately. |
| `executor.rs` (`execute_gateway_chat`) | After validation and before `run_candidate_loop`: normalize once, run the firewall once, store the redacted request and the `RedactionMap` in `ExecutionContext`. Bonus: the request is no longer parsed again per candidate on failover. |
| `executor_io.rs` (`build_upstream_request`) | Render from the redacted request, not from the raw body. |
| `executor_io.rs` (`finish_successful_candidate`) | Restore the original values in the client JSON before sending it. |
| `streaming.rs` | `StreamRelayState` gets a `Restorer`, called for every frame that `translate_sse_event` emits and in `finalize_stream_tail`. |
| `features/privacy/` (new module) | Detector, policy, placeholder, restorer, catalog loader. |
| `shared/db_core/migrations.rs` | Column `apiKeys.privacyPolicy` (JSON, NULL means use global). Global settings go into JSON in the existing `settings` table. |

## Request flow

1. Authentication, the 128 MiB body limit, and validation run as they do now.
2. `parse_request(client_format, body)` runs once and produces a `NormalizedChatRequest`.
3. The policy comes from the API key, or from the global settings if the key has no override. In `off` mode the flow is exactly the same as now.
4. All text fields are scanned (see Detection). The result is a list of findings with type, byte range, and rule id.
5. The allowlist and false-positive filters are applied.
6. The policy picks the action: `block` returns 400 without naming the values, `log_only` records the findings and sends the original text, `redact` replaces the values with placeholders.
7. Every candidate is rendered from the same redacted request, so failover uses the same placeholders.
8. The response goes through the `Restorer`, then the count and types of findings are recorded in the request details.

```mermaid
flowchart TD
    A["Client request<br/>/v1/chat/completions, /v1/messages, /v1/responses"] --> B["Auth, 128 MiB body limit, validation"]
    B --> C["parse_request once<br/>NormalizedChatRequest"]
    C --> D{"Policy<br/>API key or global"}
    D -- off --> R1["Render from original request"]
    D -- "log_only / redact / block" --> E["Scan all text fields<br/>Aho-Corasick + regex + PII patterns"]
    E --> F["Allowlist and false-positive filters"]
    F --> G{"Action"}
    G -- block --> X["400 privacy_blocked<br/>no values"]
    G -- log_only --> R1
    G -- redact --> H["Replace with placeholders<br/>store RedactionMap in ExecutionContext"]
    H --> R2["Render per candidate<br/>from redacted request"]
    R1 --> U["Upstream provider"]
    R2 --> U
    U --> T["translate_response / translate_sse_event<br/>to client format"]
    T --> S{"RedactionMap present?"}
    S -- no --> K["Response to client"]
    S -- yes --> Q["Restorer<br/>JSON or SSE per channel"]
    Q --> K
    K --> L["Record count and types of findings<br/>in request details, no values"]
```

Example block response:

```json
{"error": "sensitive data blocked", "code": "privacy_blocked", "types": ["secret", "nik"]}
```

## Placeholders

Proposed format: `<RTX_EMAIL_1>`, `<RTX_PHONE_2>`, `<RTX_NIK_1>`, `<RTX_CARD_1>`, `<RTX_SECRET_3>`. All start with `<RTX_`, so the streaming restorer only holds back a text tail that matches that prefix. The style is close to the common Presidio placeholders (`<EMAIL_ADDRESS>`), so models tend to copy them intact. They are ASCII with no quotes or backslashes, so they are safe inside JSON strings.

Rules:

- **Deterministic:** numbering follows the order of first appearance from the start of the conversation (system, then messages in order). The same value always gets the same placeholder within one request.
- **No random salt:** the same input gives the same output, so provider prompt caching still hits. Agents resend the whole conversation every turn and the conversation only grows at the end, so numbers for old values do not shift.
- **One secret type:** all Betterleaks findings become `SECRET`. The model does not need to know the vendor, and the vendor type is still logged.
- **Collisions:** numbers that already appear as literal text in the input are skipped. The restorer only replaces placeholders that are in this request's map; placeholders the model invents are left as is.
- **Map lifetime:** the map lives only in memory for one request (in `ExecutionContext` and the streaming task), then it is dropped. Values are held in a type that wipes its content on drop, using the existing `zeroize_bytes` in `shared/security`.
- **Hint to the model:** if there is at least one placeholder, one short sentence is added at the end of the system prompt, for example “Values like \<RTX\_EMAIL\_1> are redacted placeholders; copy them exactly when you need the value.” The policy can turn this off.

### Tool call arguments in the request

`NormalizedToolCall.arguments` holds JSON text. If it is valid, the arguments are parsed, each string value is scanned in decoded form, and the JSON is serialized again only if there are findings. This matters for PEM private keys, which are written with `\n` inside JSON. If the arguments are not valid JSON, they are scanned as plain text. Tool results (`tool` role messages, for example the content of a `.env` file the agent read) are scanned as normal message content, and they are the most common source of leaks.

## Restoring values in the response

The restorer runs after translation, on data that is already in the client format. So the restorer only needs to understand the three client formats (OpenAI Chat, Anthropic Messages, OpenAI Responses), and the passthrough case is covered too.

The replacement context decides the value's form:

- In plain text fields (`content`, `text`, `thinking`), the value is inserted as is.
- In fields that hold JSON text (`function.arguments`, `partial_json`, Responses arguments), the value is inserted JSON-escaped without quotes, so the arguments stay valid if the value contains quotes or backslashes.
- In the non-streaming Anthropic tool\_use `input`, which is already a JSON object, the value is inserted as is into the matching string.

### Loose placeholder matching

Models sometimes change the look of a placeholder. Phase 5 restores these variants, in plain text and in JSON text, in non-streaming and streaming (code: `redact/map.rs`, `stream_restore/hold.rs`):

- Any case: `<rtx_email_1>`.
- Up to two spaces or tabs inside the brackets: `< RTX_EMAIL_1 >`.
- No brackets: `RTX_EMAIL_1`. It needs a word boundary on both sides, so `xRTX_EMAIL_1` or `RTX_EMAIL_1x` stay as they are. In a stream, a bracket-less placeholder at the very start of a delta is left alone when the text before it ended with a word character.
- Brackets come in pairs: `<RTX_EMAIL_1` with no closing `>` is not restored.

A loose form is restored only when its exact id is in this request's map, so the model cannot make Routrix insert any other value. A look-alike with an unknown id stays as text and is not counted as `unresolved`. The streaming hold also starts on `R` or `r` (for the bracket-less form) and stays bounded at the same maximum tail.

In JSON text a bare placeholder right after an escape sequence (`\n`, `\t`, `\r`, `\b`, `\f`, `\"`, `\\`, `\/`, `\uXXXX`) is restored, for example `\nRTX_EMAIL_1`. An even run of backslashes (`\\n`) is a literal backslash and a letter, not an escape, so the word rule applies.

### Non-streaming

The client JSON is walked and every placeholder that is in the map is replaced. One recursive function over `serde_json::Value` is enough, with a list of keys that hold JSON text.

### Streaming

The problem: a placeholder can be split between two deltas, for example `<RTX_EM` and then `AIL_1>`. The restorer keeps a small buffer per channel:

| Client format | Channel | Delta field | End of channel |
| --- | --- | --- | --- |
| OpenAI Chat | `choices[i]` | `delta.content`, `delta.reasoning_content`, `delta.tool_calls[j].function.arguments` | `finish_reason` or `[DONE]` |
| Anthropic Messages | block `index` | `text_delta.text`, `thinking_delta.thinking`, `input_json_delta.partial_json` | `content_block_stop` |
| OpenAI Responses | `item_id` + `content_index` | `response.output_text.delta`, `response.function_call_arguments.delta` | `.done` event or `response.completed` |

How it works:

1. The new delta is appended to the channel buffer.
2. Complete placeholders are replaced.
3. A tail that may be the start of a placeholder (`<`, `<R`, `<RTX_EM`, up to a maximum of about 32 characters) is held back. The rest is sent as the delta in the same frame.
4. If the held tail passes the maximum length without `>`, it is released as is. In tool-call arguments (JSON text), `<` can also arrive as the escape `\u003c`, which needs an odd run of backslashes before `u`. A run longer than the buffer cannot be held whole, so only its last backslash is held, and only when the run is odd. The released part is then always an even count, so the parity is right whatever the chunking.
5. At the end of the channel, the rest of the buffer is sent as one extra delta before the closing frame.

```mermaid
sequenceDiagram
    participant P as Provider
    participant T as translate_sse_event
    participant R as Restorer (buffer per channel)
    participant C as Client

    P->>T: delta "Send to <RTX_EM"
    T->>R: delta in client format
    Note over R: "<RTX_EM" may start a placeholder, hold it
    R->>C: delta "Send to "
    P->>T: delta "AIL_1> now"
    T->>R: delta in client format
    Note over R: buffer is "<RTX_EMAIL_1> now"<br/>placeholder complete, replace from RedactionMap
    R->>C: delta "budi@contoh.id now"
    P->>T: end of channel
    T->>R: content_block_stop / finish_reason / .done
    Note over R: send the rest of the buffer, if any
    R->>C: closing frame
```

Events that carry the full text (`response.output_text.done`, `response.output_item.done`, `response.completed`, `message_start`) are replaced in full, like non-streaming JSON. The extra delay is at most one placeholder, about 20 characters, so users do not notice it. Token usage extraction in `emit_translated_sse_frames` is not affected because it reads the `usage` field.

## Detection

### Secrets: the Betterleaks catalog

Gitleaks now only takes security patches, and its author moved to Betterleaks (MIT). The catalog is used as is, without running its Go code.

- **Source:** `config/betterleaks.toml` from commit `774597e9e5bc6ea4216babd67abcedaafbbb22f5`, copied as is into the repo at `apps/server/assets/privacy/betterleaks.toml`, with `LICENSE-betterleaks` next to it. The binary embeds it with `include_str!`. To update, run `scripts/update-betterleaks-catalog.sh` (it pulls a new commit) and review the diff. `scripts/extract-betterleaks-cases.py` rebuilds the test cases in `apps/server/tests/fixtures/betterleaks-cases.json`.
- **Content:** 509 rules, 459 rule filters, and 1 global filter. A catalog test pins these counts, so an update must change them on purpose.
- **Prefilter:** Aho-Corasick over all keywords (case-insensitive). Only rules whose keywords appear run their regex.
- **Regex:** `regex::bytes::RegexBuilder` with `.unicode(false)`, which matches the ASCII semantics of RE2 in Go. In the default Unicode mode, 4 rules exceed the size limit and RAM rises to about 690 MB. In ASCII mode, the rules compile in about 0.2 seconds with about 39 MB extra. Regexes compile lazily when their keyword first hits.
- **Filters:** 459 rules have a `FilterExpr`, plus one global filter. Many of them use `tokenRatio` (secret length divided by the cl100k token count, dropped at 2.5 or more). The token count comes from `tiktoken-rs` with the cl100k\_base data embedded in the binary, so it works offline.
- **Word list:** Betterleaks has a `failsTokenEfficiency` function that uses an English word list. No catalog filter calls it (a test asserts 0 uses), so the word list is not vendored.

`tokenRatio` values tested in Rust:

| String | Ratio | Result |
| --- | --- | --- |
| `your_api_key_here` | 4.25 | dropped |
| `changeme_password_example` | 6.25 | dropped |
| `AKIAIOSFODNN7EXAMPLE` | 2.50 | dropped (exactly at the threshold) |
| random GitHub token | 1.03 | kept |
| 32-character hex | 1.00 | kept |

`FilterExpr` is written in the Betterleaks expression language (`internal/exprruntime`, based on expr-lang). Routrix evaluates a Rust subset of it (`catalog/expr/`). A catalog test parses every filter. Rules with a filter that the subset does not support still run, but are lowered to `log_only`, so they cannot cause false redactions. Eight rules are in this group: `box-api-access-token`, `generic-password`, `github-legacy-oauth-client-id`, `github-legacy-oauth-client-secret` (these need `fragment_raw`), `generic-api-key` (a map closure), `mapbox-api-token`, `mapbox-secret-token`, and `upstash-developer-api-key.1` (`fromBase64` and `%`).

Component rules (multi-part rules with `components`, 47 in the catalog) are not supported either. They run as `log_only`, as do their `skipReport` helper rules. The Betterleaks `validate`, `analyze`, and `revoke` features (live checks against the vendor) never run.

The upstream allowlist holds example-looking Google keys. GitHub push protection may flag the vendored file. Maintainers should expect this when they update the catalog.

Validation: 1,766 test cases were extracted from `rules/*.go` (Match and NoMatch literals) into `apps/server/tests/fixtures/betterleaks-cases.json`. Rust regex results are identical to Go in both modes. The suite runs in CI through the real detector (`catalog/suite_tests.rs`):

- Match: 906 of 906 are found.
- NoMatch: 755 of 779 are dropped. The 24 that remain come from 10 named rules, and every one of them is `log_only` (a test checks this), so they cannot redact or block. The list with reasons is in `suite_tests.rs`.

Rule ids are `catalog-<id>` (for example `catalog-github-pat`), category `secret`. The report key in request details is `secret:catalog-<id>`. A catalog rule follows the `secret` action of the policy, so it may block. The key-shape heuristic never blocks (see above).

Alternatives considered: Kingfisher (MongoDB, Rust, Apache-2.0) imports the Betterleaks catalog plus about 83 rules of its own and can be an extra source later. TruffleHog was rejected (AGPL, detectors are Go code), secrets-patterns-db was rejected (beta, conflicting license), detect-secrets was rejected (27 Python plugins).

### Credentials known to Routrix

Routrix stores the upstream keys of all providers and its own API keys. All those values go into a separate Aho-Corasick automaton and are matched exactly, whatever their format, including vendors that are not in the catalog. Category `credential`, rule id `routrix-known-credential`, default `block`, because there is no valid reason to send gateway credentials to a provider.

- The automaton is rebuilt when a key is added, changed, or deleted. Values are held in a type that is zeroized on drop.
- Values shorter than 12 characters are skipped so they do not match normal text.
- No false positives, because the match is on exact values.

### Custom rules

Status: shipped in phase 3a. For internal formats or vendors that are not in the catalog, admins add their own rules on the Privacy page (Rules tab). Rules live in `privacyFirewall.customRules`:

```json
{"id": "wz-key", "keywords": ["wz_live_", "wz_ult_"], "regex": "wz_(live|ult)_[A-Za-z0-9]{8,}", "category": "secret", "enabled": true}
```

Schema:

- `id` is required: a slug of lowercase letters, digits, `-` or `_`, starting with a letter or digit, at most 40 bytes. It must be unique. Findings show it as `custom-<id>`.
- `keywords` is required: 1 to 20 strings, each 3 to 100 characters after trim. They go into one Aho-Corasick automaton (ASCII case-insensitive). A rule's regex only runs on text that holds one of its keywords.
- `regex` is required: 1 to 500 bytes. Empty matches are ignored.
- `category` is required: one of `email`, `phone`, `nik`, `card`, `ip`, `credential`, `secret`. The action comes from the policy action of that category. A rule has no mode of its own.
- `enabled` is optional and defaults to `true`.
- Any other field is rejected.
- At most 50 rules per policy.

Regex compile: ASCII mode first (`unicode(false)`). If that fails (for example the pattern uses `.` or `\w` in a way that needs Unicode), it compiles again in Unicode mode. Both attempts use the same limits: compiled size 1 MiB and DFA size 4 MiB. A rule that fails both is invalid.

Validation errors name the rule id and a fixed reason. They never include the keyword, regex, or text. Reasons are:

- `id is required`, `id must be a slug of lowercase letters, digits, '-' or '_' (max 40)`, `duplicate id`
- `unknown field`
- `keywords must be a list`, `keywords must hold 1 to 20 entries`, `keywords must be strings`, `each keyword needs 3 to 100 characters`
- `regex must be 1 to 500 characters`, `regex does not compile or is too large`
- `category is required`, `unknown category`
- `enabled must be true or false`
- `at most 50 rules`, `customRules must be a list`, `rule must be an object`

Save (settings PATCH) is strict: one invalid rule rejects the whole policy with 400. Loading a stored policy is lenient: an invalid or duplicate stored rule is skipped with a warning (rule id and reason only), and the rest of the policy, including every other rule and all category actions, stays enforced.

Custom rules skip the `tokenRatio` filter, because the admin already knows the format.

### Key-shape heuristic

Status: shipped in phase 3a. It catches vendor keys that have no catalog rule and no custom rule, based on the shape “vendor prefix, up to two short segments, separator, long random value” (for example `sk-ont-...`, `wz-ut-...`, `xyz_live_...`). Code: `apps/server/src/features/privacy/heuristic.rs`.

Regex (applied to every scanned string):

```
\b[A-Za-z]{2,8}(?:[-_][A-Za-z0-9]{1,10}){0,2}?[-_]([A-Za-z0-9]{8,}(?:[-_][A-Za-z0-9]{8,})*)\b
```

The shape alone matches many identifiers, so a hit must pass these filters:

- The value (capture group 1) has at least 20 letters and digits, not counting `-` and `_`.
- If the value has `-` or `_` inside, every piece between separators needs a letter plus a digit or mixed case. Words, dates, and numbers in kebab-case or snake\_case names do not count.
- The value mixes letters and digits. Letters only (a long word) and digits only (a number) are dropped. The exception is an all-hex value of 24 or more characters.
- The Shannon entropy of the value is at least 3.0 bits per character.
- The match is not next to `/`, `+`, or `\` (paths, URL segments, base64 runs).

Behavior:

- Rule id `heuristic-key-shape`, category `secret`. There is no keyword prefilter: the regex runs on all text.
- The action follows the `secret` category. A heuristic finding is never blocked: if the category action is `block`, the finding is redacted instead, because it is a guess. `log_only` and `redact` apply as set.
- The Recommended preset sets `secret` to `redact`, so heuristic hits are replaced by `<RTX_SECRET_n>`.
- A heuristic finding in the Try it drawer has a Make custom rule button (see Rules tab). The heuristic prefix table from the original design is not built yet.
- A random part with `-` or `_` inside is matched whole (fixed after phase 3a, which stopped at the first separator).

### Categories `credential` and `secret`

Both categories use the placeholder `<RTX_SECRET_n>`, but they come from different sources:

- `credential`: values Routrix knows exactly (provider keys and Routrix API keys, rule id `routrix-known-credential`). Recommended preset: `block`.
- `secret`: keys and tokens found by the Betterleaks catalog (`catalog-<id>`), by shape (the heuristic), or by custom rules. Routrix does not know them. Recommended preset: `redact`.

Default policy: every category `log_only`.

### Overlapping findings

Several detectors can match the same text. Findings that overlap in one field are merged into one finding per merged span (`dedupe_findings` in `rules.rs`):

1. The winner has the strictest action under the policy (block, then redact, then log only), so a weak rule never downgrades a block.
2. Tie: priority `credential` > custom rules = catalog rules > heuristic = NER (`person`, `address`) > personal data (PII).
3. Tie: the longest match, then the earliest finding.

The winner's range grows to cover the whole merged span, so no fragment of a loser stays in the text.

### Try it endpoint

`POST /api/privacy/scan` previews what the rules find in pasted text.

- Needs a dashboard session and a CSRF token, like other mutating dashboard routes.
- Body: `{"text": "...", "rules": [...]}`. `rules` is optional. If present, it replaces the saved custom rules for this scan only (unsaved edits), validated like a save. A bad rule returns 400 with `ruleId` and a fixed `reason`. Any other field in the body is rejected.
- `text` is at most 64 KB (UTF-8 bytes), otherwise the request fails as too large. The whole body is limited to 256 KB.
- Response: `findings` (each with `category`, `ruleId`, `start`, `end`, `action`), `counts` (`total`, `byCategory`), `offsets: "utf16"`, and `nerPartial` (true when the model failed or ran out of time and only the regex rules ran). Offsets are UTF-16 code units, so `text.slice(start, end)` in JavaScript gives the match.
- Findings are merged with the same dedupe as the gateway. `action` is the action under the active policy (`off`, `log_only`, `redact`, `block`).
- The preview also matches the provider secrets of active connections. It does not match Routrix’s own API keys, because they need a database lookup for each request.
- The text is scanned in memory and dropped. It is never logged, traced, stored, or echoed back in an error. The response holds positions and rule ids only.

### Privacy page editor

Phase 1 and 2 used a card on the Settings page. The editor is now on the Privacy page (see Logs and dashboard). It has:

- A `secret` row in the category table, next to the other categories.
- A custom rules editor: list of rules, and a form with id, keywords (one per line), regex, category, and enabled. “Use recommended actions” does not touch custom rules.
- A Try it drawer: paste text, press scan, and see the findings with ranges, categories, rule ids, and actions. It sends the unsaved rules from the editor, so a rule can be tested before saving.
- A rule controls section (phase 3b): lists of disabled catalog rule ids, allowed values, and allowed patterns. `ruleActions` now has an action select on the Rules tab.
- Catalog findings show a source label “Catalog · `<id>`” in the Try it drawer only. Usage shows category counts only.
- A Make custom rule button on heuristic and catalog findings in the Try it drawer. It opens the rule form with a draft: the keyword is the short prefix of the finding (up to 24 characters) and the regex is that prefix plus a shape of the rest. The draft never contains the full secret value.
- A regex that does not compile shows its error under the regex field.

### Rule controls

Rule controls are part of the `privacyFirewall` settings value. Code: `rule_controls.rs`.

- `disabledRules`: a list of rule ids. A catalog rule can be written with or without the `catalog-` prefix (`generic-api-key` or `catalog-generic-api-key`). A disabled rule never reports. `routrix-known-credential` cannot be disabled, and credential findings are never dropped by controls.
- `allowlist`: `{"literals": [...], "regex": [...]}`. A finding is dropped when its text equals a literal, or when a regex matches inside it (searched, not anchored). Regexes compile like custom rule regexes.
- `ruleActions`: a map from rule id to `log_only`, `redact`, or `block`. It replaces the category action for that rule. `routrix-known-credential` cannot be set. A catalog rule that runs as `log_only` (unsupported filter or component rule) stays `log_only` whatever the action says.
- Default: `generic-api-key` is `log_only`, because it fires on ordinary code. A `ruleActions` entry overrides this.

Limits: 200 rule ids in `disabledRules`, 200 entries in `ruleActions`, 200 literals, 100 regexes, 80 bytes per rule id, 500 bytes per literal or regex.

Save is strict. A bad value returns 400 with `{"error": "invalid privacy policy", "ruleId": ..., "field": ..., "reason": ...}`. `field` is one of `disabledRules`, `allowlist`, `allowlist.literals`, `allowlist.regex`, or `ruleActions`. `reason` is a fixed text, for example `too many entries`, `credential rules cannot be disabled`, `invalid regex`, `unknown action`. It never holds an entry text.

### Personal data: own patterns

There are no ready-made rules for NIK or Indonesian phone numbers, so these patterns are written in-house, kept small, and tested with fake sample data.

| Type | Pattern | Extra validation | Default |
| --- | --- | --- | --- |
| EMAIL | `local@domain.tld` | TLD at least 2 letters; sample domains such as `example.com` are skipped | redact |
| PHONE | `+62`, `62`, or `0`, then `8`, then 8 to 11 digits, with optional spaces, dots, or hyphens | total length 10 to 13 digits | redact |
| NIK | 16 digits | province code 11 to 94, valid DDMMYY birth date (plus 40 for women), sequence number not 0000; the word “NIK” or “KTP” nearby raises confidence | redact |
| CARD | 13 to 19 digits, with optional separators | Luhn and known card network prefixes | redact |
| IP | IPv4 | skip loopback, `0.0.0.0`, and version-like strings | log\_only |

NPWP can be added with its format pattern. Bank account numbers have no reliable pattern, so they are not covered.

### Names and addresses (optional NER)

Status: shipped in phase 5. Off by default. It adds the categories `person` and `address` (placeholders `<RTX_PERSON_n>` and `<RTX_ADDRESS_n>`), default action `log_only` in every preset, including Recommended. NER is a global setting only: there is no per-key switch, but the per-key category actions for `person` and `address` still apply. Full guide: [ner.md](ner.md).

- **Model:** `knowledgator/gliner-pii-base-v1.0` (int8, Apache-2.0) through `gline-rs` and ONNX Runtime 1.20.1. It is not bundled. The admin turns NER on in the Privacy page, reads the confirm dialog, and Routrix downloads it once (pinned URLs, sizes and SHA-256). Prompt text stays on the server.
- **Platforms:** macOS arm64, Linux x86_64, Linux aarch64 (glibc, no musl). Elsewhere the state is `unavailable`.
- **Failure:** on a timeout, a load failure, a model error, or a permit wait over the cap, Routrix rescans without the model (regex detectors and address cues). The result is never cached and the request gets `nerPartial: true`. Best effort continues with the regex result. Strict policies follow `onGuardFailure`: `fail_closed` rejects, `fail_open` sends the regex-protected body, never the original. A regex `block` finding still blocks. Details: [ner.md](ner.md#when-ner-fails).
- **Thresholds:** `ner.thresholds.person` (default 0.5) and `ner.thresholds.address` (default 0.3).
- **Merge:** NER findings rank below catalog and custom rules, equal to the heuristic, and above the PII patterns.
- **API:** `GET`, `POST` (202, or 409) and `DELETE` on `/api/privacy/ner`. States: `not_installed`, `downloading`, `verifying`, `ready`, `update_available`, `failed`, `unavailable`.
- **Cost:** about 0.5 GB RAM while the model is loaded and up to about 0.8 GB under load (Docker on Linux: about 455 MB loaded, about 500 MB in a burst of 10 x 20 KB; the 0.8 GB leaves room for real traffic, which peaked at 1.2 GB before the batch dropped to 120). See [Performance, NER](#ner).

Settings (inside `privacyFirewall`):

```json
{"ner": {"enabled": true, "thresholds": {"person": 0.5, "address": 0.3}}}
```

Download hosts and timeouts, RAM numbers, address cues, quality, troubleshooting, and the upgrade steps for `gline-rs`, `ort` and the model are in [ner.md](ner.md).

### False positives in code

Long hashes (git SHAs, lockfile checksums), UUIDs, and base64 data often look like secrets. Mitigations: the `tokenRatio` filter, known noisy rules (for example `generic-api-key`) set to `log_only` by default, the allowlist of literals or regexes (always global, a key cannot override it), and `disabledRules` or `ruleActions` for one catalog rule.

Noisy rules: on the Findings tab, a top rule links to the Rules tab, filtered to that rule. There, the action select sets the rule’s action. Off adds the id to `disabledRules`. Log only, Redact, and Block write `ruleActions[<rule id>]`. “Same as type” uses the type’s action. The Routrix credential rule cannot be turned off. There is no automatic tuning: look at the counts and decide per rule.

## Policy

Policy shape (JSON):

```json
{
  "mode": "redact",
  "categories": {"credential": "block", "secret": "redact", "email": "redact", "phone": "redact", "nik": "redact", "card": "redact", "ip": "log_only"},
  "disabledRules": ["generic-api-key"],
  "ruleActions": {"github-pat": "block"},
  "allowlist": {"literals": ["support@perusahaan.co.id"], "regex": ["^sk-test-"]},
  "customRules": [{"id": "wz-key", "keywords": ["wz_live_", "wz_ult_"], "regex": "wz_(live|ult)_[A-Za-z0-9]{8,}", "category": "secret", "enabled": true}],
  "systemHint": true,
  "onGuardFailure": "fail_closed"
}
```

- `mode` is `off`, `log_only`, `redact`, or `block`, and can be overridden per category.
- Global settings are stored as JSON in the `settings` table under the `privacyFirewall` key, with no migration.
- Per-key overrides are stored in the `apiKeys.privacyPolicy` column (schema v9). NULL means use global.
- The dashboard Playground has no key and uses the global settings.

### Per-key policy

Status: shipped in phase 4. A key can override part of the global policy.

- Override fields: `mode`, `categories`, `disabledRules`, `ruleActions`, and `onGuardFailure`. A field that is absent inherits the global value.
- `allowlist` and `customRules` always come from the global policy. A key cannot override them.
- Credential rules always block. A key override that sets a credential rule to another action, or disables it, returns 400 on write.
- Per-key `mode: "off"` is a kill switch for that key. Traffic of the key is not scanned.
- Playground and requests without a key use the global policy.
- API: `GET /api/keys` includes `privacyPolicy` for each key (`null` means use global). `PUT /api/keys/:id` with a `privacyPolicy` object sets the override. `privacyPolicy: null` clears it. The override is validated like the global policy, and a bad value returns the same 400 shape.
- The API key modal offers “Use global policy” or an override of these fields.
- `systemHint` stays always on. It is not a per-key field.

### onGuardFailure

`onGuardFailure` is `fail_closed` (default) or `fail_open`. It applies only to runtime guard failures (see Runtime guards). A policy that cannot be read or is invalid is still a 500, whatever this field says. It can be set globally and per key. On the Privacy page the two values are labeled “Stop the request (safer)” (`fail_closed`) and “Send it anyway (riskier)” (`fail_open`).
- Default for existing and new installs: `log_only`, which records findings but does not change traffic. The Policy tab warns while the mode is not `off`. A mode change asks to confirm when you press Save. The Policy tab offers “Use recommended actions” (phase 1: Routrix credentials block, the rest log\_only; from phase 2: all categories redact, IP log\_only; from phase 3a: credential block, secret redact).

## Logs and dashboard

- `requestDetails.data` gets a `privacy` object with the mode, count per type, block status, and scan time, for example `{"mode": "redact", "findings": {"secret:aws-access-token": 1, "email": 2}, "blocked": false, "scanMs": 2.1}`. No values and no value hashes, because hashes of short values such as phone numbers can be brute-forced.
- Console Log gets one line per request, for example “privacy: 3 findings redacted (secret 1, email 2)”.
- The Usage page shows a badge with the finding count per request.
- Dashboard page **Privacy** (`/dashboard/privacy`) with three tabs: Policy, Rules, and Findings. The Settings page keeps a link to it. The API key modal only offers “use global” or an override. The header button **Try it** opens a drawer that scans pasted text. The old `#test` link opens Policy with the drawer open.
  - **Policy:** a Mode card (four modes, “Use recommended actions”, and “If checking fails”). “Stop the request (safer)” is `fail_closed`. “Send it anyway (riskier)” is `fail_open`. Below it, “What to look for” shows a summary, “Customize per type”, and the names and addresses row (NER).
  - **Rules:** “Always allow” (allowlist), then one table of all rules with a search, a data type filter, and “Changed only”. The action select per rule has “Same as type”, Off (`disabledRules`), Log only, Redact, and Block (`ruleActions`). The Routrix credential rule has no Off. Custom rules: add and edit (the form validates the regex while typing, rejects rules without keywords or that fail to compile, and has a live test box). Import and export as JSON.
  - **Findings:** a stacked daily chart by action, bars by data type and by API key, and top rules. Each top rule links to Rules, filtered to that rule. Heuristic prefixes have a “Make custom rule” button.
- All policy edits save through one Save bar: mode, categories, rules, allowlist, NER on or off, sensitivity, memory, and `onGuardFailure`. The bar lists the changes before you save. Unsaved changes warn before you leave the page. Download, cancel, and Remove model act at once.
- Findings API `GET /api/privacy/findings?days=7|30|90` (default 7, other values return 400). It needs a dashboard session and reads only the aggregate tables. Response fields: `days`, `totals`, `byCategory`, `topRules` (top 10), `ruleCounts`, `byApiKey` (top 20, with `apiKeyId`, `name`, `deleted`), `daily` (one entry per UTC day, oldest first), and `heuristicPrefixes` (`prefix`, `count`, `lastSeenAt`). Each count object has `total`, `blocked`, `redacted`, and `logOnly`. Rows without a key show as “No key / Playground”.
- Dashboard endpoint `POST /api/privacy/scan` for the Try it drawer: returns the ranges and types of findings, processed locally, not sent upstream, not stored. Useful to tune the allowlist.
- Rules API `GET /api/privacy/rules` lists every rule for the Rules tab, sorted by id: `{ rules: [{ id, category, source, locked }] }`. `source` is `builtin`, `catalog`, or `custom`. `locked` is `true` for the Routrix credential rule. It needs a dashboard session (401 without one).
- Optional: response header `X-Routrix-Redactions: 3` to the client for debugging. `x-routrix-*` headers are already never forwarded upstream (`request_builder.rs`).

## Playground usage tools

Playground can let the model read your usage data. This is off by default. It has two opt-in layers:

1. **Global setting:** `chatUsageAccess`, on the Usage page (card "Playground access", `features/usage/ui/ChatUsageAccessCard.svelte`). Default is off. The server enforces it. A client that asks for usage tools while the setting is off gets a normal chat without tools.
2. **Per pane:** when the setting is on, Playground shows an attach button. Only panes where you attach Usage get the tools.

Tools (read-only):

- `usage_stats`: totals for requests, tokens, and cost, plus a per-day list. Arg: `period`.
- `usage_breakdown`: usage grouped by `group` (`providers`, `models`, `accounts`, `apiKeys`). Args: `period`, `group` (required), `limit` (1 to 50, default 10).
- `usage_request_details`: recent requests with `requestRef`, status, and an error category. Args: `period`, `provider`, `model`, `status`, `page`. Each page has at most 50 rows.
- `usage_error_detail`: the stored error body of one failed request. Arg: `requestRef` (required). You must allow it first (see Error body approval).

`period` is `all` (default), `today`, `24h`, `7d`, `30d`, or `60d`.

What the upstream model provider receives when you attach Usage: usage stats, breakdowns, and request details (`requestRef`, timestamp, provider, model, status, error category, connection alias). If you allow it, the provider also gets one masked error body. This data leaves your machine, so turn it on only if you accept that.

Safeguards:

- Key and connection IDs become aliases: `key_` or `conn_` plus 6 hex characters (longer if two IDs collide). The UI maps aliases back to names. The model never sees the real IDs.
- An alias is an HMAC of the ID, with a key derived from the master key. It stays the same across turns. It changes if you rotate the master key.
- Request IDs become `requestRef`: `req_` plus 12 hex characters, made the same way.
- Request details carry no error body. Each error becomes a category: `quota`, `rate_limit`, `auth`, `timeout`, `upstream`, or `unknown`.
- A turn runs at most 4 tool rounds. After that, the model must answer without tools, and a notice says the answer may be incomplete.
- Every round goes through the normal gateway path, so the privacy firewall scans tool results like any other message.
- If the upstream rejects `tools`, Routrix retries the plain question without tools and shows a notice.

### Streaming

The final answer and the tool status frames stream live. If the first round fails, the client gets that error status. If a later round fails, the `200` stream has already started, so the failure arrives as an error frame in the stream.

### Error body approval

1. The model calls `usage_error_detail`. The turn pauses, and Playground shows **Allow** and **Deny**.
2. The approval token is HMAC-signed, bound to your dashboard session and to that request, single-use, and valid for 5 minutes.
3. **Allow** sends the stored error preview to the model. Routrix never fetches it again from the upstream. **Deny** tells the model that you refused.

The preview was masked when it was stored. Routrix masks it again with the current rules before it sends it. This masking does not depend on the policy mode, so emails are masked under the default policy too. Sample domains such as `example.com` are not masked. Masking is pattern-based and can miss values, so read the question before you allow it.

Code: `apps/server/src/features/usage/chat_tool.rs`, `apps/server/src/features/usage/chat_approval.rs`, and `apps/server/src/features/gateway/dashboard_tools.rs`.

## Playground privacy tools

Playground can let the model explain the privacy settings and propose a change to them. This is off by default. It has two opt-in layers:

1. **Global setting:** `chatPrivacyAccess`, on the Privacy page (card “Playground access”, `features/privacy/ui/ChatPrivacyAccessCard.svelte`). Default is off. The server enforces it. A client that asks for privacy tools while the setting is off gets no privacy tools.
2. **Per pane:** when the setting is on, you attach Privacy in a Playground pane. Only panes where you attach it get the tools.

Tools:

- `privacy_guide`: plain-language help on the settings. Arg: `topic` (`modes`, `categories`, `actions`, `onGuardFailure`, `try-it`, `findings`, `how-to-set`). Without a topic it lists the topics. The text is in `features/privacy/chat_guide.md`. Update it when this document or the Privacy page text changes.
- `privacy_settings`: the current mode, the action per category, `onGuardFailure`, whether NER is on, counts of custom rules, allowed values, disabled rules, and rule actions, and a `customRules` list of your own rules (`id`, `category`, `enabled`, `keywords`, `regex`) so the model can turn one off or remove it. Built-in rules are not listed. It never returns allowed values or the text of disabled rules and rule actions. It reads the global policy, not per-key overrides.
- `privacy_update`: proposes a change. It does not save anything.

The upstream model provider receives the results of these tools.

Guardrails for `privacy_update`:

- A suggestion never writes. The server validates it, sends an approval frame, and ends the turn. The settings change only after you press **Allow**.
- The approval token is HMAC-signed and bound to your dashboard session. It carries the exact patch and `baseHash`, a hash of the saved `privacyFirewall` value it was made for, so the client cannot change them. It is valid for 300 seconds, and its nonce works once.
- Only `mode`, `categories.<id>.action`, `onGuardFailure`, and your own custom rules (through the rule operations below) can change. Any other field, including a raw `customRules` key, is rejected. Change it on the Privacy page.
- `mode: "off"` is rejected. The chat cannot turn the firewall off.
- The server computes the diff (before and after for each field) and marks each change that weakens protection (`weakens`). The order is off, log only, redact, block, and `fail_open` is weaker than `fail_closed`. Playground shows a warning for such a change.
- **Allow** is a compare-and-swap. The server checks `baseHash` and saves in one database transaction, with the same strict validation as `PATCH /api/settings`. If the settings changed in the meantime, nothing is saved and you must ask again.
- At most one proposal per tool round. Another `privacy_update` in the same round is rejected.
- **Deny** or an expired token saves nothing, and the model is told the result.

### Custom rules from Playground

`privacy_update` can add, turn on or off, and remove your own custom rules. Example: "add a rule for NPWP".

- Operations: `addRule {id, keywords, regex, category, enabled?, samples {match, noMatch}}`, `setRuleEnabled {id, enabled}`, and `removeRule {id}`. Each takes one object or an array. There is no edit: remove and add in one proposal.
- At most 3 rule operations per proposal, and one operation per rule id. Only your own rules can change. Built-in rules and unknown ids are rejected. The 50-rule cap still applies, and a duplicate id is rejected.
- A new rule passes the same strict parse as a rule saved from the Privacy page (keywords required, regex up to 500 bytes, Rust `regex`, one of the 9 categories). A regex that matches empty text is rejected.
- The rule's action follows its category. NPWP has no category of its own, so it uses one of the 9 (for example `nik`), and the keyword (for example `npwp`) must appear in the text for the regex to run.
- `addRule` needs 1 to 5 sample texts that must match and 1 to 5 that must not, each up to 500 bytes. The server runs the rule on them before it signs a token. If any sample gives the wrong result, the proposal is rejected with the result per sample, and no token is made.
- The approval card shows the full rule (id, category, keywords, regex) and each sample with the expected and the real result.
- Removing or turning off a rule marks the change `weakens`, and Playground shows the red warning. Adding or turning on a rule does not.
- Samples stay in the token and the approval card. They are not saved, and they are removed from what goes back to the model after Allow or Deny, so a new rule cannot block the reply to its own approval.
- The upstream model provider sees the keywords and regex of your rules (through `privacy_settings` and the proposal).

Code: `apps/server/src/features/privacy/chat_tool.rs`, `apps/server/src/features/privacy/chat_update.rs`, `apps/server/src/features/privacy/chat_update_rules.rs`, `apps/server/src/features/usage/chat_approval.rs`, and `apps/server/src/features/gateway/dashboard_tools/privacy_approval.rs`.

## Validation, tracing, and incident handling

Principle: an error is better than a leak, and a placeholder is better than broken JSON. Routrix never silently sends the original text as a fallback.

If the stored policy cannot be read or is invalid, Routrix rejects gateway requests with 500 and logs a warning. It does not fall back to `log_only`. The failure is not cached, so the next request reads the policy again. If the setting is invalid, save the privacy settings again. A missing setting still means the default policy.

### Safe by design

- Redaction works on `NormalizedChatRequest` fields, not raw bytes. The body to the provider is still rendered through serde, so the JSON is always valid.
- Placeholders are ASCII with no quotes or backslashes, safe in any JSON string.
- Tool call arguments are parsed, only string values are replaced, and the JSON is serialized again. The structure is not touched.

### Runtime guards

| Side | Check | On failure |
| --- | --- | --- |
| Request | The rendered request parses; a rescan finds zero findings | `fail_closed` (default): reject with `privacy_internal_error`. `fail_open`: send the original, only if the policy allows it. A NER failure is the exception: `fail_open` sends the regex-protected body, never the original (see [NER failure](ner.md#when-ner-fails)) |
| Request | Round-trip identity: `restore(redact(x)) == x` | Same as above |
| Response | The client JSON stays valid after restore | Send the placeholder version, record the error |
| Response | Tool arguments that were valid before restore stay valid after it | Send the arguments with placeholders, record the error |
| Response | Remaining placeholders from the map count as `unresolved`; similar forms (`<rtx_email_1>`) count as `nearMiss` | Recorded, does not block |

The `onGuardFailure` field (`fail_closed` or `fail_open`) is part of the policy and applies only to these guard failures (see onGuardFailure).

### Rollout and tests

- **Shadow mode:** in `log_only`, redaction and restore still run silently and the round trip is checked, but the request is sent as the original. Bugs show up from real traffic with no risk.
- **Kill switch:** global and per key, no restart.
- **Tests:** round trip for 3 client formats times 3 provider formats (streaming and non-streaming, including passthrough), SSE split at every byte position, `proptest` property tests (random text plus secrets, the round trip must be identical), and fixtures from real provider responses that are already redacted.

### Tracing without values

- `requestDetails.data.privacy` is extended: `policySource` (key or global), `catalogVersion`, findings per rule with the field location (for example `messages[4].content`), `placeholders`, `restored`, `unresolved`, `nearMiss`, `scanMs`, `restoreMs`, and `guardError`.
- Response header `X-Routrix-Privacy: redacted=2;restored=2;unresolved=0`.
- Streaming: the headers go out before the first frame, so the header only has the real `redacted` count (`restored` and `unresolved` are 0). The final counts are sent as one SSE comment line right before the stream's final frame (`[DONE]` for OpenAI, `message_stop` for Anthropic, `response.completed` for Responses): `: x-routrix-privacy redacted=2;restored=2;unresolved=0`. It is sent only when something was redacted. It is not sent when the stream ends without a final frame or the client leaves early; the counts are still in `requestDetails`. SSE clients ignore comment lines, and Routrix's own SSE parser skips them. A value in a comment is only a count, never text from the request.
- Error codes separate from upstream errors: `privacy_blocked` and `privacy_internal_error`. When upstream returns a 4xx, a `redacted=true` flag is recorded, so the error rate of redacted requests can be compared with the rest.
- **Opt-in debug per key with a TTL:** stores the redacted request and the response before restore for replay. Sensitive values are already placeholders, but the rest of the prompt is still user data, so it must be opt-in and deleted automatically.

### Incident handling

| Event | Automatic | Admin action |
| --- | --- | --- |
| Request guard fails | Request rejected, nothing sent | Check the trace, reproduce in the Try it drawer, fix; meanwhile set the key to `log_only` |
| Provider returns 4xx after redaction | Error forwarded with `redacted=true`, not retried with the original text | Replay through opt-in debug |
| Restore makes tool arguments invalid | Send the placeholder version | Fix escaping, add a test |
| Model changes the placeholder | Client sees the placeholder | Allowlist that value or set the key to `log_only`; loose matching (phase 5) already restores case, space and bracket variants of ids in the map |
| Leak (false negative) | None | Rotate the secret (the only real fix), add a rule or custom regex |
| Widespread bug after an update | — | Global kill switch to `off` or roll back |

General runbook:

1. **Detect:** alert when the rate of `privacy_internal_error`, `unresolved`, or 4xx on redacted requests rises compared with normal requests.
2. **Contain:** kill switch, or set the affected keys to `log_only`.
3. **Diagnose:** request details, Try it drawer, debug replay.
4. **Fix:** rules, allowlist, or code. Every incident becomes a regression test.
5. **Recover:** turn it back on through shadow mode first, then `redact`.

## Performance

Release-build measurements of the shipped catalog (manual benchmarks in `apps/server/src/features/privacy/bench_tests.rs`, run with `--release` and `--ignored`; numbers vary with machine load):

| Prompt size | Scan time |
| --- | --- |
| 100 KB of code | about 3.5 to 4 ms (one run under load: 7.5 ms) |
| 1 MB | about 34 to 69 ms |
| 32 MiB | about 0.8 to 1.4 s |

The detector (catalog, Aho-Corasick, filters) loads on first use and takes about 17 to 22 ms. The release binary is about 15.4 MB after the catalog and tokenizer were added. The size before was not measured cleanly, so the increase is not known.

The earlier prototype (cloud sandbox, 4 cores) measured about 2 ms per 100 KB, 62 to 65 MB of RAM after loading the catalog and tokenizer, and a 0.26 second startup. The RAM figures are not re-measured for the shipped code.

CI guard: the test `catalog_100kb_scan_within_budget` runs in a debug build. A cold 100 KB scan must take under 500 ms, and a cache hit under 50 ms. The release benchmark `bench_100kb_under_5ms` asserts under 5 ms but is ignored by default, because it needs a release build and a quiet machine.

Optimizations in place:

- **Lazy compilation:** the detector, each regex, and the tokenizer load on first use, so startup and initial RAM are smaller.
- **Per-message cache** (`cache.rs`): agents resend the whole conversation every turn. A shared in-memory LRU cache keyed by the SHA-256 (`ring`) of the message text plus a hash of the policy (a policy or custom rule change gives a new version) stores the list of hits (category, rule id, byte range). It never stores the text or a matched value. Old messages are not scanned again. The size is bounded at 16 MB.
- **Large bodies:** scans above 256 KB run through `spawn_blocking` so tokio workers are not held (`pipeline.rs`). A 32 MiB body takes about 1 second without the cache.

More on CPU and latency:

- `off` mode adds no cost: scanning and restore are skipped entirely.
- The parse-once refactor reduces work on failover, because the request is no longer parsed again per candidate.
- Streaming restore only holds a buffer of about 32 bytes per channel.
- The 100 KB CI guard is a debug-build budget (see above).

### RAM

| Component | Estimate | Notes |
| --- | --- | --- |
| Catalog regexes (ASCII) | up to about 39 MB | Compiled lazily, so much smaller at first |
| cl100k tokenizer for `tokenRatio` | about 20 MB (prototype) | The rest of the prototype's 62 to 65 MB total. Loaded lazily when a `tokenRatio` rule first hits |
| Routrix credentials, custom rules, heuristic | under 1 MB | Small automata |
| Per-message LRU cache | at most 16 MB | Fixed bound in `cache.rs` |
| Per request: redacted text and `RedactionMap` | the size of the request text | Temporary. Counts text only: image data is not scanned or copied. 32 MiB of text means about 32 MiB extra while the request runs |

### NER

Optional NER has its own limits: [ner.md](ner.md#limits). Measurements: [Performance and RAM](performance.md).

- **Concurrency:** at most 2 model runs at the same time (Privacy page, Model settings, Memory: Faster = 2 or Lower memory = 1; applied on Save), shared by gateway requests and the Try it drawer. Other scans wait up to 30 s for a permit.
- **Second pass:** in `log_only`, the shadow check runs regex rules only, so the model runs once per text. In `redact`, the redacted text is rescanned with the model. A request with all texts in the scan cache does not load the model.
- **Deadline:** one 10 s budget per request, shared by all its chunks. If it runs out, Routrix keeps the regex result and marks the request `nerPartial` (see Names and addresses).
- **RAM and latency:** about 0.5 GB while loaded, up to about 0.8 GB under load (see Cost above). About 1.3 s for 5 KB, about 7 s for 30 KB, and 50 KB or more falls back to regex. Measured on macOS arm64 in a release build only, before the smaller batch of T6 (which lowers the peak on macOS).
- **Idle unload:** the model is freed after 5 minutes without a scan (setting `ner.idleUnloadMinutes`: 1, 3, 5, 15, 30 or 60), and the next scan loads it again (about 1.1 s).

### Logs

- One line per request in Console Log (in-memory buffer, 500 lines, `shared/console_log.rs`), only counts and types of findings.
- Tracing spans `privacy.scan` and `privacy.restore` with durations.
- Heuristic finding logs are aggregated per minute so the console is not flooded.
- Original values, partial values, and value hashes are never written.

### SQLite

Current state (checked on `development` `d75ffba`):

- sqlx 0.9.1, one `SqlitePool` with 4 connections for reads and writes, WAL, `synchronous=Normal`, `busy_timeout` 5 seconds (`shared/db_core/mod.rs:155-164`).
- No write queue or batching. Every finished request opens one transaction in `record_usage_and_detail` (`features/usage/repo.rs:49-106`): insert `usageHistory`, update key usage, roll up `usageDaily`, then `requestDetails`, then commit.
- In WAL, readers (Usage page, SSE feed) are not blocked by writers. Only writers queue behind each other.

Privacy design:

- **No periodic flush and no new write transaction.** Privacy data is written in the same `record_usage_and_detail` transaction, following the `upsert_daily_usage_rollup` pattern. No extra writer queues, and privacy data commits or rolls back with usage.
- The `privacy` object in `requestDetails.data` adds about 200 to 500 bytes per request and follows the existing retention.
- Table `privacyNerPartialDaily` (`day`, `apiKeyId`, `count`): requests whose NER scan fell back to the regex detectors. Same 90-day retention.
- Table `privacyFindingsDaily` (`day`, `apiKeyId`, `ruleId`, `category`, `action`, `count`), with a composite primary key on all columns except `count` (schema v9). Only counts are stored, never values. Rows without a key use `apiKeyId` `''`. The Findings tab reads from this table, not from `requestDetails` JSON.
- Table `privacyHeuristicPrefixes` (`prefix`, `count`, `lastSeenAt`) for the “Make custom rule” button. Only prefixes such as `wz_live_` are stored, not values.
- Retention: a job deletes rows older than 90 days from both tables. It runs at startup and then daily (`privacy/retention.rs`).
- All privacy writes use `INSERT ... ON CONFLICT DO UPDATE`, not SELECT then UPDATE. sqlx transactions are `DEFERRED` by default, and a transaction that starts with a read and then upgrades to a write can fail with `SQLITE_BUSY` at once, without waiting for `busy_timeout`.
- The opt-in debug table is the only separate write: 24-hour TTL, size limit per key. Today the only periodic DB job is the pricing scheduler (`features/usage/catalog_sync.rs:237-275`), so TTL cleanup and the 90-day retention need a new job with the same pattern, or run now and then during writes.
- Existing limits that do not come from this feature: the 4-connection pool is shared, and every usage SSE event runs a query per subscriber. Usage write failures are only logged to the console without retry, and privacy data inherits that behavior.

### Storage

- Binary and image: the Betterleaks TOML and the cl100k BPE data. The word list is not included. The release binary is about 15.4 MB; the increase over the old binary is not measured.
- Settings and custom rules: a few KB in the `settings` table.
- Database: about 200 to 500 bytes per request in `requestDetails`, plus aggregate tables that grow per day, per key, and per rule, not per request.

## Roadmap

Detection ships first, so false-positive data comes from real traffic before anything is rewritten. Each phase leaves Routrix releasable.

| Phase | Scope | How to verify |
| --- | --- | --- |
| 1. Detection | Parse-once refactor, `privacy` module, EMAIL, PHONE, NIK, CARD, IP patterns, credentials known to Routrix, global policy with `off`, `log_only`, `block`, request detail records, error-preview scrub, Settings card with warning and confirmation dialog, Usage badge, fix for `tool_calls` in the OpenAI Chat stream fallback. Plan: `.grimoire/plans/20261221-01-privacy-firewall-phase1.md` | No planted value in the DB or logs in any mode, `block` sends nothing upstream, existing gateway tests unchanged |
| 2. Reversible redaction | Placeholders, `RedactionMap`, restorer for JSON and SSE in 3 client formats, runtime guards, `onGuardFailure`, shadow round-trip check in `log_only`, system hint | Round trip for 3 client formats times 3 provider formats, streams split at every byte position, `proptest` round trip |
| 3a. Heuristic and custom rules (done) | `secret` category, per-policy rule set, key-shape heuristic, custom rules, overlap dedupe, `POST /api/privacy/scan`, Settings card editor and the Try it drawer. Plan: `.grimoire/plans/20261222-02-privacy-firewall-phase3a.md` | Backend and frontend tests for each part |
| 3b. Secret catalog (done) | Betterleaks TOML, Aho-Corasick and lazy ASCII regex, `tokenRatio` with tiktoken, `FilterExpr` evaluator (Rust subset), per-message cache, rule controls (`disabledRules`, `allowlist`, `ruleActions`), Make custom rule on catalog findings. Plan: `.grimoire/plans/20261222-04-privacy-firewall-phase3b.md` | 1,766-case suite in CI (all Matches found, 24 NoMatch hits left in 10 log-only rules), 100 KB debug budget test, release benchmark |
| 4. Per-key policy and Privacy page (done) | Schema v9 with `apiKeys.privacyPolicy` (including the import version gate), override in the API key modal, Privacy page with 4 tabs (the Settings card moves there; the revamp later made 3 tabs), `privacyFindingsDaily` and `privacyHeuristicPrefixes`, retention job, `onGuardFailure` (`fail_open`) for guard failures, `GET /api/privacy/findings`. Plan: `.grimoire/plans/20261223-02-privacy-firewall-phase4.md` | Migration and import tests, Findings tab reads only aggregate tables |
| 5. Optional NER and tuning (done) | `Detector` trait, categories `person` and `address`, optional GLiNER NER through `crates/ner-engine` (downloaded model, manifest, thresholds, Indonesian address cues), Privacy page NER section, loose placeholder matching, noisy-rule shortcut in Findings (removed in the Privacy page revamp). Plan: `.grimoire/plans/20261224-01-privacy-firewall-phase5.md` | Golden test with the real model (F1 Indonesian 0.90 person, 0.84 address with cues), RAM and latency measured on macOS arm64 only (Linux not measured) |

Phase 4 closed these leftovers:

- Backslash at a stream boundary: no bug found. Boundary tests were added for escapes in stream restore.
- `fragment_raw` is supported in catalog filters. `generic-password` and the two `github-legacy-oauth` rules stay `log_only` by decision, and so does `generic-api-key`.
- The `EvalError` warning is fixed.
- The e2e tests can use `ROUTRIX_E2E_PORT` when port 20127 is busy.

Code facts that shape the phases (checked on `b8af5ed`):

- The request is parsed up to three times today: once in `validate_chat_request` (`executor.rs:149`) and once per candidate in `build_upstream_request` (`executor_io.rs:46`). Phase 1 parses once.
- `parse_request` already keeps only 7 fields, so rendering from the normalized request does not drop more than today.
- No SSE frame is forwarded as raw bytes: same-format frames are still re-serialized (`streaming.rs:406`). The restorer needs hooks only in `emit_translated_sse_frames` and `finalize_stream_tail`.
- No type wipes secrets on drop yet; `zeroize_bytes` is a free function. Phase 1 adds that type.
- Provider error bodies (up to 4 KB) are stored in `requestDetails` after only a bearer and `sk-` scrub (`executor_io.rs:87`). Phase 1 runs the detectors on them.
- Routrix API keys are stored only as hashes, so they are matched by format (`sk-` plus three groups of 12 hex characters) and then confirmed by hash lookup. Provider credentials are already decrypted per request in `load_active_connections_decrypted`, so no credential cache is needed.
- Settings are not cached and the gateway does not read them today. Phase 1 adds a policy cache in `ProductionState`.

NER options for phase 5:

| Option | Size | Notes |
| --- | --- | --- |
| Presidio (Microsoft, MIT) | chart requests 1 GiB RAM and 1 CPU, limit 2 GiB; spaCy model `en_core_web_lg` about 750 MB; English image about 500 MB | Too heavy as a default, fits as an optional sidecar |
| spaCy `xx_ent_wiki_sm` | 11 MB | Multilingual, PER/LOC/ORG, F about 83; still needs a Python container; no Indonesian pipeline |
| GLiNER multi PII (ONNX int8) | smallest file 349 MB | Needs about 1.3 GB RSS and loses recall on longer text; not chosen |
| `knowledgator/gliner-pii-base-v1.0` (ONNX int8) | 197 MB model | Chosen in phase 5, runs in Rust through `gline-rs` (see Names and addresses) |

## Risks

- **The model changes the placeholder** (lowercase, missing brackets, translated), so the value does not come back. Mitigation: short ASCII format, system prompt hint, tests on the models in use, and loose matching (phase 5).
- **The model loses context.** Tasks that need the value (checking an email format, debugging an expired token) can fail. Mitigation: allowlist or `log_only` mode per key.
- **Values split by the model** (for example an email spelled letter by letter) cannot be restored.
- **False negatives:** new secret formats and free-form PII such as names and addresses pass through unless optional NER is on, and NER misses some of them (spike F1 for Indonesian addresses: 0.75, or 0.84 with cues).
- **False positives in code** replace strings that are actually safe; the model sees a placeholder, and the original value is restored in the response, so the damage is limited.
- **Prompt caching:** deterministic redaction keeps the cache, but the system hint that appears on the first finding breaks the cache once.
- **Large bodies** slow down the first request before the cache fills.
- **Restore bugs on specific paths:** LiteLLM once failed to restore values on the native Anthropic path (issue #22821). Mitigation: round-trip tests cover every client and provider format pair, including passthrough, in streaming and non-streaming modes.
- **Licenses:** Betterleaks MIT (include the license notice), `tiktoken-rs` MIT, `aho-corasick` and `regex` MIT or Apache-2.0, compatible with Routrix's Apache-2.0.

## Decisions

Settled on Dec 21, 2026:

- Phase order: detection first (`log_only` and `block`), reversible redaction in phase 2.
- Default for existing and new installs: `log_only`. The Policy tab shows a persistent warning while the mode is not `off`, and a mode change asks to confirm on Save.
- Credentials known to Routrix default to `log_only`; the “Recommended” preset sets them to `block`.
- Phase 1 configuration is a Settings card; the Privacy page came in phase 4 (the Settings page keeps a link).

Settled for phase 2 (Dec 21, 2026):

- Placeholder format is `<RTX_<TYPE>_<n>>` (for example `<RTX_EMAIL_1>`). NIK and card numbers are redacted, and the placeholder keeps the last 4 digits (`<RTX_CARD_1_4321>`).
- Mode is `off | log_only | redact | block`; each category is `log_only | redact | block`. The "Recommended" preset: credential `block`; secret (from phase 3a), email, phone, NIK, card `redact`; IP `log_only`. The default install stays `log_only`.
- Streaming stays real time: a short tail is held back only while it can still become a placeholder.
- A request-side guard failure rejects the request (`privacy_internal_error`); `fail_closed` is the default. `fail_open` came in phase 4 as an opt-in. The admin sees it as a server warn log, `guardError` in the request detail, a red "privacy error" badge in Usage, and the request id in the client error.
- In `log_only`, a shadow check runs redact and restore silently and records the result (`shadow`); the original is sent.
- A response-side restore failure sends the placeholder version and is recorded as `unresolved` or `restore_invalid`; it is never rejected.
- Usage shows `redacted` and `restore` counts, the `shadow` result, and the `guardError` badge. Details from phase 1 show as before.
- Tool calls in cross-format streams: the stream translators into Claude and Responses clients carry tool calls from an OpenAI-format upstream (`content_block_start` with `tool_use` and `input_json_delta` for Claude; `output_item.added`, `function_call_arguments.delta` and `.done`, `output_item.done` for Responses). Restore therefore acts on tool arguments in all 9 client and provider combinations.

Still open:

1. Do phase 5, or stop at phase 4 (done: phase 5 shipped).

Open items after phase 5:

- The aarch64 image grew from 46.1 MB to 56.2 MB. The CI `docker-smoke` job writes the amd64 image size to its job summary on every PR.
- Reasoning items and top-level request fields are dropped when the gateway renders a request again. This is a gateway issue, not a privacy one; it is fixed on branch `fix/gateway-request-passthrough`.

## References

- [Betterleaks](https://github.com/betterleaks/betterleaks)
- [Kingfisher](https://github.com/mongodb/kingfisher)
- [Microsoft Presidio](https://github.com/microsoft/presidio)
- [gline-rs](https://crates.io/crates/gline-rs)
- [LiteLLM PII masking](https://docs.litellm.ai/docs/proxy/guardrails/pii_masking_v2) and [issue #22821](https://github.com/BerriAI/litellm/issues/22821)
- [LLM Guard](https://github.com/protectai/llm-guard)
- [NeMo Guardrails](https://github.com/NVIDIA-NeMo/Guardrails)
- [Kong ai-sanitizer](https://developer.konghq.com/plugins/ai-sanitizer/)
- [LangChain PIIMiddleware](https://reference.langchain.com/python/langchain/agents/middleware/pii/PIIMiddleware)
- [tiktoken-rs](https://crates.io/crates/tiktoken-rs)
- Routrix code: `apps/server/src/features/gateway/` and `docs/request-flow.md`
