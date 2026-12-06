# Routing Engine Audit

## Entry and resolution

`handleChat` parses the body, strips Claude context markers, resolves session identity, enforces API-key and per-key model access, handles bypass requests, detects required capabilities, and resolves combo membership (`src/sse/handlers/chat.js:38-188`). Model lookup and provider/model splitting occur through `getModelInfo` and related model services (`:195-267`). Model aliases, provider prefixes, provider-node inference, custom models and disabled-model state are DB/config-backed.

## Combo strategies

A combo target expands via `getComboModels`. Configurable per-combo/global strategies are selected (`fallback` default), with `fusion` invoking multi-panel/judge behavior and ordinary combos invoking `handleComboChat` (`chat.js:110-166`). The route supports:

- fallback ordering;
- round-robin and sticky round-robin limits;
- smart choice via a router model and confidence threshold;
- fusion/judge mode;
- nested combos;
- capacity-adapter insertion for missing capability models;
- restricted-key filtering of original and adapter models.

Session identity (`resolveSessionIdentity`) can make selection sticky; adapter stripping ensures injected capability models do not leak the synthetic model name to the provider.

## Account selection and failure handling

`handleSingleModelChat` loops until a credential succeeds or all candidates are excluded (`chat.js:275-399`). Each pass:

1. asks `getProviderCredentials` with excluded connection IDs and requested/upstream model;
2. returns 404 when no active credentials exist;
3. returns 503 with retry information when every account is rate-limited;
4. refreshes expiring credentials;
5. lazily resolves Google project IDs;
6. invokes `handleChatCore`;
7. classifies request-scoped Claude failures separately;
8. records Antigravity quota reset or marks account/model unavailable;
9. rotates only when `shouldFallback` is true.

The account fallback subsystem implements config-driven error classification (`checkFallbackError`, `open-sse/services/accountFallback.js:29-75`: text rules → status rules → request-scoped 4xx default → transient cooldown), exponential backoff with max cap (`:9-13`), per-model locks via flat `modelLock_*` fields (`:130-186`), cooldown filtering and reset (`:191-239`). Fill-first/round-robin/preferred selection ordering is inferred from service/config naming and was not fully line-read; concurrency and multi-process semantics remain unresolved without runtime tests.

## Error taxonomy

- **Request-scoped:** preserve response, do not evict a healthy account (Claude classifier at `chat.js:364-370`).
- **Account-scoped:** mark unavailable and exclude connection for this request (`:383-395`).
- **Model/quota scoped:** Antigravity RAM quota lock until reset; avoid persistent model lock (`:372-387`).
- **Transport/upstream:** core returns 502 or parsed upstream status; caller may rotate depending on classifier.
- **Empty content:** streaming/non-stream handlers can trigger failure/fallback policy; exact edge cases need golden fixtures.

## Capacity and modality routing

`detectRequiredCapabilities(body)` identifies vision/audio/tool requirements. `augmentModelsWithCapacityAdapter` can append compatible alternatives; `stripUnsupportedModalities` removes unsupported media before translation (`chatCore.js:185-195`). This is a deliberate compatibility behavior: a request may be served by a different provider model than the requested alias.

## State and concurrency

- Database persists connections, priorities, lock/cooldown metadata, aliases, combos, usage and details.
- In-process maps/locks/stickiness optimize selection and protect refresh; they do not automatically coordinate across multiple Node workers.
- Proxy pools and per-connection proxy settings influence executor dispatch.
- Background token refresh is started by custom server and app bootstrap; lifecycle duplication/failure should be tested.

## Compatibility dispositions

- **MUST PRESERVE:** deterministic combo expansion, fallback order/strategy, session stickiness, capability adapters, request-vs-account classification, reset-aware 503/retry behavior, refresh-and-retry.
- **MUST REIMPLEMENT:** selection state transitions and lock semantics with concurrency fixtures.
- **IMPROVE:** expose an explainable routing trace (without credentials), persist only durable state, and define multi-process coordination.
- **MUST PRESERVE OR EXPLICIT APPROVED DEVIATION:** fusion and smart routing already exist and may be feature-gated for maturity/operations, but cannot be silently omitted; mandatory fixtures or documented approval are required.
- **MUST PRESERVE OR EXPLICIT APPROVED DEVIATION:** dynamic browser/web providers and capacity adapters may have lower maturity or incomplete fixture coverage, but omission requires explicit pre-cutover approval. Capacity adapters are an existing compatibility behavior, not a new proposal.

## Unresolved

Exact alias precedence (alias vs provider/model vs node prefix), tie-breaking under simultaneous requests, and all provider-specific retry policies require executable tests and must not be inferred solely from README claims.
