# Performance Audit

## Static performance observations (no benchmarks executed)

| Area | Observation | Evidence/label |
|---|---|---|
| Streaming path | SSE converted chunk-wise with state machines; no full-buffer translate before first byte; stall watchdog on raw bytes | `open-sse/utils/streamHandler.js`; `chatCore.js:548-550`; verified structurally |
| Forced SSE→JSON | Aggregates stream to JSON when client prefers JSON/upstream forces SSE — inherently buffers whole response | `chatCore.js:532-539`; verified |
| Translation cost | Pivot adds a second transform; direct routes avoid it for fragile pairs | `translator/index.js:106-131`; verified |
| Token savers | RTK regex compression + optional external headroom/pxpipe calls add latency before dispatch; per-request header opt-out exists | `chatCore.js:133-144,288-343`; verified |
| Capability/modal checks | Capability lookup, modality stripping, remote image prefetch (network) per request | `chatCore.js:185-195`; prefetch is network-bound |
| Logging | Request logger writes client raw, translated, target, OpenAI-intermediate bodies (header masking disabled in `open-sse/utils/requestLogger.js:72-79`); usage + requestDetails persistence per request, batched/debounced with default max 200 records and 5KB per-field truncation (`requestDetailsRepo.js:4-8,88-140`) | `chatCore.js:172-174,350-351,433-442`; verified |
| DB driver | bun/better/node/sql.js chain; WAL, NORMAL sync, mmap 30MB, cache -64KB, busy_timeout 5s | `src/lib/db/schema.js:8-16`; verified |
| sql.js fallback | Pure-JS SQLite in-process; writes are debounced into a whole-DB export (`SAVE_DEBOUNCE_MS=100`) with flush on close/signals | `src/lib/db/adapters/sqljsAdapter.js:20-39,102-112`; verified |
| Concurrency state | In-memory locks, cooldowns, stickiness; no cross-process coordination | services evidence; inferred for multi-worker |
| Global fetch patch | `proxyFetch` patches global fetch for outbound proxies; adds indirection | `open-sse/utils/proxyFetch` (inferred from module map; not line-read) |
| Background jobs | Token refresh scheduler + quota/usage jobs run in-process; started twice-guarded (custom server + bootstrap) | `custom-server.js:16-47`; verified |
| Lazy runtime | playwright-core/wreq-js built into `/opt/lazy-runtime` in the Docker image and loaded lazily at runtime; standalone/local installs download into DATA_DIR at first use | `Dockerfile:36-52,88-90`; root `package.json` comment |
| Frontend | 306 dashboard fetch sites; heavy editors (Monaco, dnd-kit, xyflow, recharts) bundled | dependency list; static |

## Expected Rust rewrite wins (vs. inherent upstream latency)

- Lower per-request allocation/CPU for JSON/SSE transformation and regex-heavy token savers.
- True async concurrency without GC pauses; better tail latency under many concurrent streams.
- Native SQLite without JS adapter layer; no global fetch monkey-patching.
- Deterministic memory footprint; easier CPU profiling.

Realistic caveat: end-to-end latency is dominated by upstream provider time (LLM token generation). CPU-side gains will matter mostly at high concurrency and for large-context transformations, not for single-stream TTFT.

## Risks in current stack

1. Request-detail persistence of full bodies is bounded (default 200 records, 5KB truncation per field, batched flush) but can still grow with custom settings; monitor configured limits (`requestDetailsRepo.js:4-8,127-133`).
2. sql.js debounce can lose up to 100ms of recent writes on hard crash and rewrites the entire DB file per flush; native drivers preferred for durability (`sqljsAdapter.js:20-39,102-112`).
3. Headroom/pxpipe external calls block dispatch up to their timeout; ensure bounded timeouts and cache.
4. Double settings reads per chat request (handler + core paths) are DB hits; cache or batch.
5. Per-request image prefetch can fetch large remote media synchronously before dispatch.

## Recommendations

1. Add synthetic benchmarks: streaming throughput, JSON conversion, combo fallback storm, DB write rates per adapter.
2. Bound and prune `requestDetails`/logs; move heavy bodies to disk with retention policy.
3. Prefer native SQLite drivers; document sql.js durability trade-off.
4. Add regression budget for token-saver latency; make external compression async/pre-warmed.
5. Keep translation direct-route matrix growing to reduce double transforms.

## Untested areas

All performance claims are static; no load tests, no profiling, no provider latency measurements were performed in this audit (**U**).

## Related audit inventories

- Route and response-shape breadth relevant to test sizing: [`API_ROUTE_APPENDIX.md`](./API_ROUTE_APPENDIX.md) (**VI**).
- Provider/executor breadth and OAuth refresh scheduling: [`PROVIDER_REGISTRY_APPENDIX.md`](./PROVIDER_REGISTRY_APPENDIX.md), [`OAUTH_AUDIT.md`](./OAUTH_AUDIT.md) (**V/VI**).
