# API keys: limits and quotas

Every gateway request carries a Routrix API key (`Authorization: Bearer …` or
`x-api-key: …`, exactly one of them). Each key can have its own limits. You set
them on the **Keys** page of the dashboard (`/dashboard/keys`) or with
`PUT /api/keys/{id}`.

| Field | Meaning | Default on a new key |
| --- | --- | --- |
| `rpmLimit` | Requests per rolling 60 seconds | `120` |
| `concurrentLimit` | Requests in flight at the same time | `10` |
| `dailyTokenLimit` | Tokens per UTC day | `null` (unlimited) |
| `monthlyTokenLimit` | Tokens per UTC month | `null` (unlimited) |
| `lifetimeTokenLimit` | Tokens over the key's whole life | `null` (unlimited) |

- `POST /api/keys` also accepts `rpmLimit` and `concurrentLimit`. When you leave
  them out, the defaults above are used.
- A limit set to `null` is unlimited, on purpose. For example
  `PUT /api/keys/{id}` with `{"rpmLimit": null}`, or clear the field in the
  dashboard.
- The schema v5 upgrade filled the two defaults once on existing keys whose limit
  was `null`. Values you set yourself are never changed.

The key can also carry a model allow-list. A request for a model that isn't on
the list gets `403`, and `/v1/models` only lists the allowed models. See
[Request flow](request-flow.md) for where each check happens.

## Which requests count

Limits apply to keyed inference requests:

- `/v1/chat/completions`, `/v1/messages`, `/v1/responses`,
  `/v1/responses/compact`, including requests that go through a model alias
- `/api/dashboard/chat/completions` when it is called with a key

They do not apply to `/`, `/v1`, `/v1/models*`, `/v1beta/models`,
`/v1/messages/count_tokens`, `/v1/web/fetch` or the `/api/*` management routes.
The dashboard's own chat without a key keeps working as before.

## How the limits behave

**RPM and concurrency.** `rpmLimit` uses a rolling 60-second window.
`concurrentLimit` holds a slot from the moment the request is admitted until the
response body has been fully sent (JSON or SSE) or the client cancels. Both
counters live in memory in the server process, so they reset when the server
restarts.

**Token quotas.** Quotas count the `prompt + completion` tokens that upstream
providers reported, as stored in the `apiKeyUsage` table. Periods follow **UTC**
calendar boundaries: `YYYY-MM-DD` for daily, `YYYY-MM` for monthly and `*` for
lifetime. The check happens before the request is sent upstream, so quotas are
soft caps: several requests in flight at once can go over the limit a little.
Lifetime totals can only count usage that is still in the database.

**Failures are loud.** If usage can't be saved or the quota can't be read, the
request fails with `503` rather than skipping the check.

## Error responses

The body is `{"error": "...", "code": "..."}`.

| Status | `code` | `Retry-After` | When |
| --- | --- | --- | --- |
| 429 | `rpm_limit` | yes | Too many requests in the last 60 seconds |
| 429 | `concurrent_limit` | no | Too many requests in flight |
| 429 | `daily_token_limit` | yes, until the next UTC day | Daily token quota used up |
| 429 | `monthly_token_limit` | yes, until the next UTC month | Monthly token quota used up |
| 429 | `lifetime_token_limit` | no | Lifetime token quota used up |
| 503 | `quota_unavailable` | no | The quota could not be read |
| 503 | `limiter_unavailable` | no | The RPM or concurrency limiter failed |
| 503 | `usage_persistence_failed` | no | Usage for the request could not be saved |

## For contributors

The `Limiter` / `Lease` abstraction in `apps/server/src/features/keys/limiter/`
does not depend on the in-memory backend. A future shared backend (for example
Redis) must provide atomic admission, lease expiry for crashed workers, and an
explicit async `release()` that is never awaited inside `Drop`.
