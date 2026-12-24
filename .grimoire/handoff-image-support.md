# Handoff: images are dropped by the gateway (2026-12-24)

## Status
- Not started. This file is a bug case with evidence, not an approved plan. No Routrix code was changed.
- Found from GILA Brain, which sends images to Routrix for descriptions.
- Code read at `d30b848`. The deployed container (`routrix:local`) was built the same day; its exact commit was not checked.

## Problem
A client sends an image. Routrix answers 200, but the model never gets the image. The model then replies "I see no image", and the client can store that text as if it were a description. Nothing in the response tells the client that content was removed.

## Evidence
A generated PNG with the text "NOTA 7429 / Tujuan Wonosobo", sent through the deployed Routrix:

| Request | Input tokens without image | Input tokens with image | Image text read |
|---|---|---|---|
| `gemini-3.8-flash`, `/v1/chat/completions` | 7 | 7 | no |
| `claude-haiku-5.5`, `/v1/chat/completions` | 22 | 22 | no |
| `claude-haiku-5.5`, `/v1/messages` | not measured | 22 | no |
| `gpt-6-luna`, `/v1/responses` | not measured | 13 | no |

Same token count with and without the image: it is lost before the model. In a second test with a larger image, 7 of 12 models answered and none read it. The other 5 had no active credentials.

## Cause
All in `apps/server/src/features/gateway/translate/`:
- `mod.rs`: `NormalizedMessage.content` is a `String`, so there is no place for an image.
- `request_parse_helpers.rs`, `extract_text_field`: keeps only `text` and `thinking` from a content array. Used for OpenAI chat, Responses and tool results.
- `request_parse.rs`, `collect_claude_block`: the `_ => {}` arm drops `image` blocks.
- `request_render.rs`: every renderer writes `content` as plain text.

`docs/privacy-firewall.md` (Non-goals) records this as known behavior: "no images are sent to providers". So image support changes a documented privacy property. It needs a decision, not only a fix.

## Decisions needed (user)
1. Privacy firewall on, request has an image. The firewall cannot scan pixels. Options: reject with a clear 4xx, or let it pass with a visible warning. Suggested: reject by default, with an opt-in setting.
2. Remote image URLs. Suggested: pass the URL to the provider as is and never fetch it in Routrix, so there is no new SSRF path.
3. Scope of the first version. Suggested: user-message images only. PDF, audio and images inside tool results come later.

### Decision log
- 2026-12-24, item 1: for now, let images pass when the firewall is on. No reject. Discuss the final rule later (open item).
- 2026-12-24, item 2: pass remote image URLs to the provider as is. Routrix never fetches them. If the target provider format cannot take a URL, return a clear 4xx (no silent drop).
- 2026-12-24, item 3: full scope in v1. Images in user messages, tool results and assistant messages. Reason: coding agent harnesses (OpenCode) also send images, not only GILA Brain.

## Suggested tasks
1. Small and useful alone: when unsupported content is dropped, reject the request with a clear 4xx, or at least log the type and count (never the data). Check first which clients rely on the silent drop, e.g. coding agents that send screenshots.
2. Add an image part to the normalized message and keep the order of text and images.
3. Parse the three input shapes:
   - OpenAI chat: `{"type":"image_url","image_url":{"url":"data:...|https://...","detail":"..."}}`
   - Claude: `{"type":"image","source":{"type":"base64","media_type":"...","data":"..."}}` or `{"type":"url","url":"..."}`
   - Responses: `{"type":"input_image","image_url":"data:...|https://..."}`
4. Render the same three shapes for the provider format. Text-only messages must keep `content` as a string, byte for byte as today.
5. Update `docs/privacy-firewall.md` and the user docs.

## Acceptance criteria
- Every pair of the three input and three provider formats keeps the image bytes, media type and order (unit tests).
- A message with an image and no text is not dropped. `parse_claude_blocks` drops it today because it only checks text, calls and reasoning.
- Existing text-only translation tests pass unchanged.
- Base64 data never appears in logs, usage tables, request details, monitoring or debug output.
- The privacy walk (`features/privacy/walk.rs`) still scans all text next to an image and does not scan base64 as text.
- A live request with the test image returns "7429" on at least one model per provider format, and input tokens rise compared with text only.

## Check before coding
- Request body limit on the gateway route: base64 is about 33% larger than the file. The limit was not found in this review.
- Token estimation: `shared/http/monitoring.rs:391` already counts image parts as 0. Check quota and `count_tokens`.
- Fallback and combos: a combo can route an image to a text-only model. For example, `Fast` currently resolves to a DeepSeek model. Consider a vision flag per model, or a dedicated combo.

## Not related, but seen
A raw HTTP client that sent both `Authorization: Bearer` and `x-api-key` got `401 {"error":"dashboard auth denied"}` on `/v1/*`. The OpenAI SDK with the same key worked. The cause was not investigated.
