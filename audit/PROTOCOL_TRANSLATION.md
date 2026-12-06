# Protocol Translation Audit

## Evidence legend and terminology

**V** = direct source read, **VI** = inventory scan, **I** = inference, and **U** = unresolved. `open-sse/translator/formats.js:2-16` defines **13 format labels**: `openai`, `openai-responses`, `openai-response`, `claude`, `gemini`, `gemini-cli`, `vertex`, `codex`, `antigravity`, `kiro`, `cursor`, `ollama`, and `commandcode` (**V**). These labels identify internal request/response shapes and routing choices; they are **not evidence of 13 distinct wire protocols**, nor do they imply a “13 × 2” or “12 × 2” translation matrix.

## Detection

`detectFormatByEndpoint(pathname, body)` maps URL endpoints to format labels (Responses→`openai-responses`, Messages→`claude`, chat with `input[]`→OpenAI, etc.) and then uses body-shape fallback (`formats.js:18-32+`) (**V**). `handleChatCore` applies URL/source overrides and body detection (`chatCore.js:79`) (**V**). Detection parity still needs executable fixtures for ambiguous bodies (**U**).

## Translation graph

`translateRequest` (`open-sse/translator/index.js:69-181`) (**V**):

1. strips content types configured by a model `strip[]`;
2. normalizes thinking configuration and tool-call IDs;
3. repairs missing tool responses, with stricter Kiro reconciliation;
4. captures pre-translation thinking intent and session ID;
5. uses a registered `${source}:${target}` direct route when present;
6. otherwise pivots source→OpenAI→target;
7. applies target-specific finalization;
8. applies OAuth tool cloaking where configured.

A direct route **avoids the OpenAI pivot but does not guarantee losslessness**. Its parity, including thinking blocks, tool IDs, images, errors, and continuity, must be fixture-proven (**V/U**). Response translation (`index.js:184-251`) similarly chooses direct or OpenAI-pivot paths, restores tool names/cloaking, and creates stream tool-call IDs where needed (**V**). Registered imports at `index.js:321-343` are load-bearing; an unimported translator does not run (**V**).

```mermaid
flowchart LR
  Client[client format label] --> Detect[detection/override]
  Detect --> Direct{registered direct route?}
  Direct -->|yes| Pair[pair translator: avoids pivot, parity unproven]
  Direct -->|no| OA[OpenAI intermediate]
  OA --> Target[target normalizer/translator]
  Pair --> Executor
  Target --> Executor
  Executor --> Wire[provider wire encode/decode]
  Wire --> Response[response normalization/translation]
```

## Fragile-pair handling

- `claude:kiro` has a direct request route to avoid the known-risk OpenAI pivot (`index.js:106-113`) (**V**); this is not a losslessness certification (**U**).
- Thinking blocks, tool IDs, non-base64 images, and `is_error` shapes are fragile across pivots and direct pairs; fixture parity is mandatory (**I/U**, source conventions plus translator paths).
- Continuity fields such as `encrypted_content` are stripped before dispatch (`chatCore.js:46-64`) (**V**).
- Claude passthrough normalization and cache anchoring are explicit (`chatCore.js:216-217,347`) (**V**).
- Claude tool cloaking depends on OAuth token shape (`index.js:158-169`) (**V**).

## Executor transport versus translation

Specialized executors handle provider transport/wire concerns such as Kiro EventStream framing, Cursor HTTP/2 protobuf, CommandCode NDJSON, Bedrock SigV4/EventStream, Windsurf gRPC-web, and browser/web sessions (**V/VI**). **Executor-side wire decoding does not mean translation is bypassed.** The complete path can include:

1. request format detection and normalization;
2. direct or pivot request translation;
3. executor-specific wire encoding and transport;
4. executor wire decoding into a declared provider response format; and
5. response normalization/translation to the client format.

For example, Cursor can decode its wire response to OpenAI-compatible output while request/response translators and RTK pre-translation behavior remain relevant (`chatCore.js:136-144,404-424`; Cursor translator/executor files) (**V**). Each boundary needs separate fixtures (**U**).

## Streaming/SSE and conversions

- Provider-forced streaming, image non-streaming, DeepSeek-TUI handling, and `Accept: application/json` are resolved before dispatch (`chatCore.js:146-170`) (**V**).
- `handleForcedSSEToJson` aggregates when the provider streams but the client requests JSON (`chatCore.js:532-539`) (**V**).
- Streaming/non-streaming branches share lifecycle (`:541-550`) (**V**).
- Codex/Responses transformations live under `open-sse/transformer/` (**VI**).
- The watchdog observes raw upstream bytes (`open-sse/utils/streamHandler.js:182-212`) and disconnect cancellation uses the stream controller (`chatCore.js:356-363`) (**V**).
- Provider response format may differ from target format (`providerResponseFormat`, `chatCore.js:404-424`) (**V**).

## Token savers and prompt transforms

RTK, headroom, caveman, ponytail, custom prompt, REA rewriting, and pxpipe are established request-path behaviors, not silently droppable extras (**V**):

- RTK compresses tool-result/tool-role content, skips error results, and has Cursor pre-translation handling (`chatCore.js:136-144,288-289`).
- Headroom, prompt injectors, REA rewriting, and pxpipe run at `chatCore.js:291-343`.
- Cache breakpoints are re-anchored after transforms (`:345-347`).
- The per-request opt-out header is honored (`:133-134`).

Their maturity and external dependencies may vary (**U**), but cutover requires behavior fixtures or an explicit approved deviation.

## Dispositions

- **MUST PRESERVE:** detection, direct-route registry, pivot semantics, normalization, thinking/tool/continuity behavior, stream/non-stream conversion, tool-name restore/cloak, token-saver opt-out/fail-open behavior (**V**).
- **MUST REIMPLEMENT:** all mandatory scoped request/response translation and executor wire encode/decode paths, each behind fixtures (**V/U**).
- **IMPROVE:** publish a machine-readable format-label/transport matrix, separate normalization from wire codecs, and fuzz malformed upstream frames.
- **MUST PRESERVE OR EXPLICIT APPROVED DEVIATION:** web-cookie paths and external compression services; low maturity does not permit silent omission (**U**).

## Unresolved

Exact cross-provider semantics for Claude↔Kiro thinking, Gemini CLI envelopes, Antigravity inline-data rejection, Responses continuity, malformed binary frames, and browser/web provider drift require record/replay fixtures (**U**). The strict gate is 100% of mandatory scoped fixtures, not inventory counts or a percentage threshold; see [`COMPATIBILITY_TEST_PLAN.md`](./COMPATIBILITY_TEST_PLAN.md).
