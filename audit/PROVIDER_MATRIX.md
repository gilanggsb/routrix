# Provider Matrix Audit

## Method and freshness

Provider classifications are derived from the current `open-sse/providers/registry/*.js` files and executor map. The complete one-row-per-provider inventory is [`PROVIDER_REGISTRY_APPENDIX.md`](./PROVIDER_REGISTRY_APPENDIX.md). Counted values are source-derived and must be re-counted on each release; treat numeric counts as release-specific, not permanent (**VI**). Static registry presence does not prove upstream availability, login success, or deployed-version parity (**U**).

## Verified counts

- Registry modules: **151 provider modules**, plus generated `index.js` = **152 `.js` files**; the generated index has **148 active imports/array entries** because three modules are commented/hidden (**VI**, `open-sse/providers/registry/`; see [`PROVIDER_REGISTRY_APPENDIX.md`](./PROVIDER_REGISTRY_APPENDIX.md)).
- Executor map: **47 map entries including aliases**, representing **36 unique executor classes**, plus `DefaultExecutor` fallback for any unmapped provider (`open-sse/executors/index.js:39-98`) (**V/VI**). This is an executor-map entry count, not a count of unique provider modules or proof every route is runtime-tested.
- Category counts from source `category:` scan: **apikey 94**, **oauth 25**, **freeTier 20**, **webCookie 7**, **free 5** (sums to 151; one entry may lack category or share definitions).
- Auth type strings in registry entries: `apikey` 123, `none` 18, `cookie` 14, `oauth` 5 (authType can appear multiple times per file for multi-auth providers).

## Special wire protocols (executor-backed)

| Provider/executor | Wire characteristics | Evidence |
|---|---|---|
| `kiro` | AWS EventStream-style binary stream; direct Claude↔Kiro translator route | `executors/kiro.js`; `translator/request/claude-to-kiro.js`; `response/kiro-to-{openai,claude}.js` |
| `cursor` | HTTP/2 protobuf/AgentService; decoded to OpenAI-compatible output by executor; RTK pre-translate | `executors/cursor.js`; `chatCore.js:136-144`; `translator/{request/openai-to-cursor.js,response/cursor-to-openai.js}` |
| `commandcode` | NDJSON protocol | `executors/commandcode.js`; request/response translators |
| `bedrock`, `bedrock-xai` | AWS SigV4/EventStream; xAI variant speaks OpenAI Chat Completions | `executors/bedrock.js`; `executors/index.js:83-89` |
| `windsurf` | gRPC-web style transport | `executors/windsurf.js` |
| `codex` | OpenAI Responses wire, always streamed upstream; passthrough normalization | `executors/codex.js`; `chatCore.js:146-149,204-215` |
| web executors (`chatgpt-web`, `deepseek-web`, `gemini-web`, `grok-web`, `perplexity-web`, `muse-web`, `uc-web`, `veoaifree-web`) | browser-session-based upstreams; tools adapters | executor files |
| `antigravity`, `gemini-cli` | Google-family with projectId acquisition, quota strikes, inline-data error handling | `chat.js:302-310,372-387`; `chatCore.js:222` |
| `ollama-local` | Local OpenAI-compatible with host resolution and dedicated translator | `translator/request/openai-to-ollama.js`; response translator |
| `vertex`, `vertex-partner` | Vertex AI authentication/endpoint variant | `executors/vertex.js`; `executors/index.js:52-53` |

## Auth credential classes

- **OAuth provider set (25 category=oauth)** includes Claude/Anthropic, Codex, xAI/Grok CLI, Gemini CLI, Antigravity, Kiro, Cursor, Qoder (+cn), Kimi/Kimchi, Cline/Clinepass, GitHub Copilot, GitLab, Windsurf, Zed, Trae, GLM, MiniMax code variants, iFlow, Muse, Nous, Xiaomi Mimo, CodeBuddy (cn/intl). Login flow types from `src/lib/oauth/providers`: `device_code` 12, `authorization_code` 8, `authorization_code_pkce` 4, `import_token` 1, `browser_token` 1.
- **API-key (94)** general OpenAI-compatible providers handled by `DefaultExecutor` with registry transport/headers.
- **freeTier/free/webCookie** families map to web-session or no-auth providers and specialized executors.

## Registry structure and generated index

Each registry entry defines display metadata, transport (baseUrl, format, headers, auth schemes, quirks, retry policy), model list, and optional oauth/usage blocks, e.g. `open-sse/providers/registry/claude.js:1-95`. `registry/index.js` is an auto-generated static import list with **148 active imports/array entries** (the 151 provider modules include three commented/hidden modules), and 307 lines; it must not be hand-edited (`open-sse/AGENTS.md` pitfalls; verified by inspecting the file header).

## Model/capability data

Model identity, aliases, upstream IDs, supported formats, strip lists, and model types come from `open-sse/config/providerModels.js` (consumed at `chatCore.js:10,86-115`). In the registry appendix, `Top-level model count` means only root provider `models`; nested modality declarations such as `ttsConfig.models` and `embeddingConfig.models` are reported separately in notes and never added to that count. Capabilities gate modality stripping and capacity adapters (`providers/capabilities.js`; `chat.js:108,171`).

## Provider-matrix risks

- Registry quirks are critical to correctness (e.g., `cloakToolsOnOAuth`, cache-control preservation, Claude tool-type defaults) and must be treated as compatibility artifacts.
- Provider category counts can drift silently; add CI assertions comparing registry categories to a snapshot.
- Web-session providers depend on external UIs and are the least stable compatibility surface.

## Disposition

**MUST PRESERVE:** registry metadata contract, executor selection and fallback, transport/quirk fields, OAuth provider configuration. **MUST REIMPLEMENT (fixture-gated):** binary/event-stream/protobuf/NDJSON/gRPC-web adapters, including both executor wire decoding and surrounding normalization/translation. **IMPROVE:** generate a machine-readable provider matrix and snapshot tests; move ad-hoc probe URL building into guarded helpers. **MUST PRESERVE OR EXPLICIT APPROVED DEVIATION:** browser-cookie and web-UI families may remain isolated behind flags because of low maturity, but cannot be silently omitted at cutover (**U**).
