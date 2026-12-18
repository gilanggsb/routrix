# Pricing Resolution & Catalog Sync

Routrix estimates USD request costs locally using a 6-step fallback chain paired with an optional background sync from `https://models.dev/api.json`. LLM requests never make outbound pricing network calls; they only read local SQLite `kv` entries and built-in tables.

## Sync & Cost Resolution Flow

```mermaid
flowchart TD
    Boot["Server boot (with SQLite persistence)"] --> Delay["Wait 60s startup delay"]
    Delay --> BootBackfill["Run idempotent zero-cost backfill"]
    BootBackfill --> Poll["Check settings every 15m"]
    Poll --> Enabled{"pricingSyncEnabled == true and interval elapsed?"}
    Enabled -- "no" --> Poll
    Enabled -- "yes" --> Lock["Acquire single-flight lock"]

    Manual["Dashboard Settings: Sync Now (POST /api/pricing/sync)"] --> Auth{"Session + Origin + CSRF valid?"}
    Auth -- "no" --> Reject["401 Unauthorized"]
    Auth -- "yes" --> Lock

    Lock --> Fetch["GET https://models.dev/api.json (If-None-Match ETag, 30s timeout, 16 MiB cap)"]
    Fetch -- "304 Not Modified" --> SaveMeta["Update lastSyncedAt, clear lastError"]
    Fetch -- "200 OK" --> Parse["Parse slim map (provider/model and base model -> input, output, cached)"]
    Parse -- "valid JSON" --> SaveSlim["Save slim rates + ETag + meta to SQLite kv (scope: pricing_catalog)"]
    Parse -- "invalid JSON" --> SaveErr["Record sanitized lastError, keep previous cache"]
    Fetch -- "HTTP error / timeout / offline" --> SaveErr

    SaveMeta --> PostBackfill["Backfill usageHistory rows where cost = 0 and sync usageDaily"]
    SaveSlim --> PostBackfill
    PostBackfill --> Done["Return PricingSyncStatus JSON"]
    SaveErr --> Done
```

## Pricing Resolution Order

When a gateway request finishes (streaming or non-streaming) or when the zero-cost backfill runs, Routrix resolves the per-1M-token rate in this order (first match wins):

1. **User overrides** (`kv` scope `pricing`, edited via `PATCH /api/pricing` / `DELETE /api/pricing`).
2. **Provider-specific static overrides** (`PROVIDER_PRICING`, e.g. `tokenrouter`, `gh`).
3. **Free model namespaces** (`cline-free/` -> `$0.00`).
4. **Synced `models.dev` catalog** (`kv` scope `pricing_catalog`, matching `provider/model`, aliased upstream provider like `claude -> anthropic`, full model, or vendor-stripped base model).
5. **Canonical provider-agnostic table** (`MODEL_PRICING`, strips vendor prefixes such as `google/gemini-2.5-pro` -> `gemini-2.5-pro`).
6. **Glob pattern fallback** (`PATTERN_PRICING`, e.g. `claude-sonnet-*`, `gemini-*`, `gpt-5*`, `deepseek-*`, `glm-*`, `qwen*`, `kimi-*`, `minimax-*`, `grok-*`, `*-codex`).
7. **Unmatched model** -> `$0.00`.

### Token Cost Formula (`cachedTokens`)

`promptTokens` is treated as cache-inclusive. Cached tokens are clamped to `[0, promptTokens]` and billed at `rate.cached` (falling back to `rate.input` when no cached rate is defined):

```text
non_cached_input = max(0, prompt_tokens - min(cached_tokens, prompt_tokens))
cost_usd = (non_cached_input * rate.input + cached * cached_rate + completion_tokens * rate.output) / 1_000_000
```

## Storage, Backup & Safety

- **Slim cache:** Only `{ input, output, cached? }` entries plus `{ etag, lastSyncedAt, modelCount, lastError }` metadata are persisted in SQLite `kv` (`scope = 'pricing_catalog'`), keeping storage around tens of kilobytes instead of the raw multi-megabyte JSON.
- **Database export exclusion:** `GET /api/settings/database` excludes `scope = 'pricing_catalog'` from export bundles so backup size stays small; user overrides (`scope = 'pricing'`) and sync settings remain exported.
- **Fixed upstream URL & bounds:** The sync target is fixed to `https://models.dev/api.json` (not user-configurable) to avoid SSRF exposure, with a 30-second timeout, 16 MiB response cap, single-flight lock, and fail-silent offline behavior.
- **Idempotent zero-cost backfill:** Only `usageHistory` rows with `cost = 0.0` and positive token counts are updated; non-zero historical costs are never overwritten, and affected `usageDaily` cost rollups are recomputed inside the same transaction.

## HTTP API & Settings

- `GET /api/pricing/sync` (authenticated): returns `{ enabled, intervalHours, lastSyncedAt, modelCount, lastError, running, backfilledRows }`.
- `POST /api/pricing/sync` (authenticated + `Origin` + `X-CSRF-Token`): runs a single-flight sync from `models.dev`, triggers zero-cost backfill, and returns the updated status.
- `PATCH /api/settings`: accepts optional `pricingSyncEnabled` (`boolean`, default `true`) and `pricingSyncIntervalHours` (`6 | 12 | 24 | 168`, default `24`). Invalid values return `400 Bad Request`.
- **Dashboard UI:** **Settings -> Pricing Catalog Sync** lets operators toggle auto-sync, pick the resync interval (`6h`, `12h`, `24h`, `7d`), trigger **Sync Now**, inspect the last sync time/count/error, or **Reset Defaults**.
