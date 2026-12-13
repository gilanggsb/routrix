# Usage API periods and history

`GET /api/usage` and `/api/usage/stats` accept `period=today|24h|7d|30d|60d|all` (default `all`). Limited periods end at the request's current clock time, inclusive. `today` begins at UTC midnight, `24h` is rolling, and day-count periods include today and the preceding UTC calendar days. Totals, daily rows and the most recent 100 history records use the same bounds. For `all`, daily rows are the latest 90 recorded rollup days.

`GET /api/usage/history` accepts the same period plus `page` (default 1) and `pageSize` (default 100, maximum 100). Its response includes `history` and `pagination` with `page`, `pageSize`, `total` and `totalPages`; an empty result has zero total pages.

Bounded queries compare timestamp text against canonical UTC timestamps (`YYYY-MM-DDTHH:MM:SSZ`). Imported legacy timestamps in other formats, offsets, or precision may not sort or group chronologically and can produce inaccurate bounded results; they are not migrated or normalized. Unbounded results retain existing legacy behavior.
