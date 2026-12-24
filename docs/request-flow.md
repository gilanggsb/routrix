# Request flow

This page follows one inference request, for example
`POST /v1/chat/completions`, from the client to the upstream provider and back. The
same flow serves `/v1/messages`, `/v1/responses`, `/v1/responses/compact`, their
`/api/v1/*` aliases and the dashboard's **Local Chat**.

```mermaid
flowchart TD
    A[Client request] --> B{API key valid?}
    B -- no --> X1[401]
    B -- yes --> C{JSON body, at most 128 MiB?}
    C -- no --> X2[400 or 413]
    C -- yes --> D{model allowed for this key,<br/>body valid for its format?}
    D -- no --> X3[403 or 400]
    D -- yes --> E[Resolve alias, combo and<br/>provider connections into candidates]
    E -- none --> X4[404 no active provider credentials]
    E --> F{token quota and<br/>RPM / concurrency OK?}
    F -- no --> X5[429]
    F -- yes --> G[Try next candidate]
    G --> H{upstream answer}
    H -- 2xx --> I[Translate back, stream or JSON,<br/>record usage]
    H -- 429, 5xx, 401, 402, 403,<br/>network error --> J{more candidates?}
    J -- yes --> G
    J -- no --> X6[503 or 502]
    H -- other 4xx --> X7[same 4xx: upstream request rejected]
```

## 1. API key

The key comes from `Authorization: Bearer sk-...` or `x-api-key: sk-...`, exactly one
of them. A missing, unknown or disabled key gets `401`. The dashboard chat uses the
session instead and may pick one of your keys to act as.

## 2. Body

The request needs `Content-Type: application/json` and a JSON body of at most 128 MiB,
read only after the key check. Larger bodies get `413`, anything else that is not JSON
gets `400`.

## 3. Validation

- `model` must be a non-empty string.
- If the key has a model allow-list and the model is not on it: `403 model access
  denied`.
- The body must parse as a request in the client's format (OpenAI Chat, Anthropic
  Messages or OpenAI Responses), otherwise `400`.
- `stream: true` asks for a server-sent event stream back.

## 4. Building the candidate list

Routrix turns the requested model into an ordered list of candidates, each one a
provider connection plus an upstream model name:

1. **Aliases.** If the name is an alias, Routrix follows it, up to 5 hops.
2. **Combos.** If the result is the name or id of a combo, it expands into the combo's
   models in their configured order. Otherwise it is a single model.
3. **Provider pinning.** Each model may be written as `<provider>/<model>`. The part
   before the slash matches a connection's provider id, the connection's prefix, or
   the prefix of the provider node it belongs to. Without a slash, every active
   connection is a candidate.
4. **Connections.** For each model, active provider connections are taken in priority
   order (highest first, then oldest). A connection without a base URL is skipped. If
   the connection uses a proxy pool, that proxy goes with the candidate.

No candidates at all gives `404 {"error": "no active provider credentials"}`.

## 5. Key limits

For a request made with an API key, before anything goes upstream:

- **Token quotas** (daily, monthly, lifetime) are checked against recorded usage.
  Over the limit gives `429` with `code` `daily_token_limit`, `monthly_token_limit`
  or `lifetime_token_limit` and, where it applies, `Retry-After`. If usage cannot be
  read: `503 quota_unavailable`.
- **Admission** takes one slot from the requests-per-minute window and one
  concurrency permit. Refusals give `429` with `code` `rpm_limit` (with
  `Retry-After`) or `concurrent_limit`. The concurrency permit is held until the
  response body, including a stream, has finished or the client has gone away.

Details are in [API key limits and quotas](api-keys.md).

## 6. Trying candidates

For each candidate in order:

1. **Outbound guard.** The upstream URL must resolve to a public address. Loopback,
   private, link-local and other non-public addresses are refused, so a provider on
   `localhost` or the local network cannot be used. A refused URL ends the request
   with `400` instead of trying the next candidate.
2. **Translation.** The request is converted from the client's format to the
   provider's format (OpenAI-compatible or Anthropic-compatible) and sent, through the
   candidate's proxy if it has one.
3. **The answer decides what happens next:**

| Upstream answer | Routrix does |
| --- | --- |
| `2xx` | Uses this candidate (step 7). |
| `429` | Tries the next candidate and remembers that a provider was rate-limited. |
| `5xx`, other non-2xx, or a network error | Tries the next candidate. |
| `401`, `402`, `403` | Tries the next candidate (likely a bad or exhausted credential). |
| any other `4xx` | Stops and returns that status with `upstream request rejected`. The upstream error body is kept for the console log and request details. |

If every candidate failed:

- some answered `429`: `503 all provider accounts rate-limited` with
  `Retry-After: 60`,
- otherwise, if the last rejection was `401` or `403`: `502 upstream provider rejected
  credentials`, if it was `402`: `502 upstream provider returned quota/payment error`,
- otherwise, if every candidate timed out before it sent a status: `504 upstream request
  timed out`,
- otherwise `502 upstream request failed`.

## 7. Response and usage

Routrix translates the upstream response back into the client's format and returns it
as one JSON body, or as server-sent events when the client asked for `stream: true`.
When the response finishes, it records the request in the usage history and request
details (provider, model, tokens, status, timing) and charges the tokens to the API
key, which is what the token quotas read. The **Usage** page and the live usage stream
show in-flight requests while they run, and the **Console Log** page shows each
attempt, including the "trying next" steps.

## Other gateway routes

| Route | Behaviour |
| --- | --- |
| `GET /v1` | Lists the advertised endpoints. Needs a key. |
| `GET /v1/models`, `/v1/models/info`, `/v1beta/models` | Model lists for clients, filtered by the key's model allow-list. Need a key. |
| `POST /v1/messages/count_tokens` | Local estimate only, never sent upstream: about one token per 4 characters of the request body. |
| `POST /v1/responses/compact` | Same flow as `/v1/responses`, always non-streaming. |
| `POST /v1/web/fetch` | Fetches `{"url": ...}` through the same outbound guard (public addresses only) and returns status, final URL, content type and up to 512 KiB of body. |

Key limits do not apply to these routes; see [API key limits and quotas](api-keys.md).
