# Logging and diagnostics

Routrix keeps the latest 500 structured log entries in an in-memory ring buffer (oldest
evicted at capacity) and mirrors sanitized error and warning lines to `stderr`. The
dashboard console log (`/dashboard/console-log`, backed by `GET /api/console-logs`,
`DELETE /api/console-logs`, and `GET /api/console-logs/stream`) stays behind dashboard
session authentication. If container `stdout`/`stderr` is unavailable, the in-memory
ring buffer and dashboard console log continue to work.

## Stable log fields

Each entry in `/api/console-logs` and `/api/console-logs/stream` uses a fixed JSON shape:

| Field | Type | Notes |
| --- | --- | --- |
| `seq` | integer | Monotonic sequence number (does not reset on clear). |
| `ts` | string | UTC timestamp (`YYYY-MM-DDTHH:MM:SSZ`). |
| `level` | string | `info`, `warn`, or `error`. |
| `source` | string | Subsystem label (for example `http`, `usage`, `gateway`, `server`). |
| `message` | string | Scrubbed summary line. HTTP 5xx entries use `route=<matched-route> status=<code> category=<category> duration=<duration>`; usage failures use `operation=<operation> [status=<code>] category=<category>`. |
| `operation` | string, optional | Fixed operation or matched-route label (max 64 chars). Omitted when unset. |
| `category` | string, optional | Fixed error category label (max 64 chars). Omitted when unset. |
| `request_id` | string \| `null` | Server-generated correlation ID (`req-...`). |
| `api_key_name` | string \| `null` | Display name of the calling API key for `/v1/*` and keyed dashboard chat requests (`null` when unkeyed). Control characters are stripped and values are capped at 64 characters. Key secrets, hashes, and key IDs are never logged. |
| `provider`, `provider_name` | string \| `null` | Upstream provider ID and display name when applicable. |
| `model`, `requested_model` | string \| `null` | Resolved model and client-requested model (scrubbed, capped at 200 characters). |
| `status` | integer \| `null` | HTTP status code when applicable. |
| `duration_ms` | integer \| `null` | Elapsed duration in milliseconds when applicable. |
| `detail` | string \| `null` | Scrubbed diagnostic detail kept in memory only (not printed to `stderr`; capped at 4096 characters globally, 256 characters for usage failures). |

Mirrored `stderr` lines follow a single-line format:

```text
[<level>] <source>[ request_id=<id>][ key=<api_key_name>]: <message>
```

HTTP 5xx logging records only the matched route template (or `unmatched`), status code,
fixed category (`internal_server_error`, `not_implemented`, `bad_gateway`,
`service_unavailable`, `gateway_timeout`, or `server_error`), and duration. Usage
handlers log fixed operation labels (`usage_stats`, `usage_history`, `usage_breakdown`,
`usage_request_details`, `usage_stream`, `usage_stream_snapshot`) with fixed error
categories; repeated identical SSE snapshot failures on the same stream are deduplicated
to at most one entry per operation and category every 30 seconds. Query strings, request
headers, cookies, credentials, prompts, request/response bodies, and raw SQL are never
logged.

## Request correlation (`x-request-id`) workflow

Every routed HTTP response carries a server-generated `x-request-id` header (`req-`
followed by 32 lowercase hex characters). Client-supplied `x-request-id` headers are
ignored and never echoed.

1. Capture the `x-request-id` response header from the failing client call or browser
   network panel.
2. Search for `request_id=<id>` in container logs or open `/dashboard/console-log` and
   filter by that request ID.
3. Open the entry's **Log detail** modal to inspect `api_key_name`, parsed operation and
   category, timeline of related entries, and copy the request ID.

Non-5xx responses still receive `x-request-id` without emitting an HTTP 5xx error entry.
Failures that happen after an SSE stream starts (such as `usage_stream_snapshot`) are
logged under the original stream's `request_id` without sending a second HTTP response.

## Console-log filters

`/dashboard/console-log` filters the in-memory entries client-side (all active filters
combine with logical AND):

- **Level:** `All`, `Info`, `Warn`, or `Error`.
- **API key:** dropdown built from `api_key_name` values currently in the buffer, plus
  `All` and `No key` (matches entries without a key name). If a selected key is evicted
  or cleared from the buffer, zero rows are shown and a removable `key: <name>` chip
  lets you reset the filter.
- **Search:** case-insensitive substring match across `message`, `source`,
  `api_key_name`, `provider`, `provider_name`, `model`, and `request_id`.
- **Request ID:** exact match on `request_id`, toggled from a log row or via **Filter
  this request** in the detail modal, with a removable `filter: <id>` chip.

## Inspecting Docker logs safely

Keep `docker logs` bounded by time and line count, and filter by `request_id`:

```sh
docker logs --since 15m --tail 200 --timestamps <container>
docker logs --since 15m --tail 200 <container> 2>&1 | grep -F 'request_id=<id>'
```

## Log rotation responsibility

Routrix does not write log files or rotate logs. It keeps at most 500 entries in memory
and writes mirrored error/warning lines directly to `stderr`. Operators own log
retention and rotation at the runtime or host layer (for example, Docker logging driver
`max-size` and `max-file` options, `journald`, or `logrotate`).

