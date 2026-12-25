<!-- plan
status: in-progress
phase: 1 of 1
-->
# Plan: Console Log redesign (request table + side sheet)

_Run or resume: load the grimoire skill, read its `references/plan-execute.md`. `Read first` paths are in that skill._

**Goal:** Make Console Log easy to scan: one row per request, details in a side sheet, per mockup v4.
**Branch:** feat/console-log-redesign
**Commits:** one per task on this branch (`T<n>: <summary>`), no push
**Approach:** Client-side grouping of the existing 500-line buffer by request_id - no backend change. Rejected: server-side grouping (new API, out of scope).
**Assumptions:** Mockup `.grimoire/mockups/console-log-v4.html` is the visual reference; all UI text English; colors only `--rx-*`; histogram = last 20 time buckets over buffered lines; request status "pending" when no line has a status yet.
**Out of scope:** Backend, buffer cap, time-range filter, URL-synced filters, pattern grouping.
**Security:** none: UI-only, shows the same already-redacted fields.
**Created:** 2026-12-25

## Tasks

### [ ] T1. Logic: request grouping, query parsing, histogram (CODER: native)

- Waits on: none
- Read first: references/code-rules.md
- Files: frontend/web/src/features/console-log/logic/console-log-view.ts (edit), logic/console-log.ts (edit), tests/console-log.test.ts (edit)
- Interface: `groupRequests(entries): RequestGroup[]` (id, startedAt, status|null, model, apiKey, node, latencyMs, title=last message, worstLevel, lines sorted); `systemEntries(entries)`; `parseQuery(text): {tokens: {key,value}[], free: string}` keys status (200, 4xx, 5xx), model, key, level; `filterGroups(groups, query)`; `buildHistogram(entries, buckets=20)` → `{ok,warn,error}[]`. Search covers message, operation, category, status, detail.
- Test: grouping merges lines by request_id, newest first; pending when no status; `status:5xx` matches 502; free text matches detail; histogram counts per level.
- Edge cases: entries without request_id → system list only; unknown query key → treated as free text; empty buffer → [] and zero buckets.
- Verify: `cd frontend/web && npm run test:unit` -> pass

### [ ] T2. Page: toolbar, histogram, request table, System tab (CODER: native)

- Waits on: T1
- Read first: references/code-rules.md, references/ui-design-rules.md
- Files: frontend/web/src/features/console-log/ui/ConsoleLogPage.svelte (edit), ui/ConsoleLogPage.css (edit), state/console-log-state.svelte.ts (edit: selectedRequestId, query, tab)
- Interface: header Live/Paused toggle + Copy + Clear; tabs Requests/System with counts; search bar with removable chips; histogram strip; 5-column table (Time · Status · Model · API key · Latency), sticky header; paused banner "N new requests waiting" + Resume; empty state; footer counts. ≤640px: 2-line row cards.
- Test: svelte-check clean; existing console-log tests still pass.
- Edge cases: Clear opens confirm dialog (ModalDialog) before DELETE, busy lock; row keyboard-focusable, Enter selects; no hard-coded hex (replace `#f5c76b` etc. with `--rx-*`); Indonesian strings removed.
- Verify: `cd frontend/web && npm run check && npm run test:unit` -> 0 errors, pass

### [ ] T3. Side sheet replaces detail modal (CODER: native)

- Waits on: T2
- Read first: references/ui-design-rules.md
- Files: frontend/web/src/features/console-log/ui/RequestSheet.svelte (new), ui/LogDetailModal.svelte (delete), ui/ConsoleLogPage.svelte (edit), ui/ConsoleLogPage.css (edit)
- Interface: sheet with status pill + title + time/#id, stats (Latency, Model, Node), tabs Timeline / Raw JSON, extra kv (API key, requested model, category, node id), actions Copy JSON + Filter this key, close button + Escape. Desktop: right column 26rem; ≤1000px: below table; ≤640px: full-screen sheet. System rows open the same sheet with single line.
- Edge cases: selected request evicted from buffer → sheet closes; focus returns to row on close.
- Verify: `cd frontend/web && npm run check && npm run test:unit` -> pass; manual check at 375 px and 1440 px

### [ ] T4. Update DESIGN.md + delete mockups (CODER: native)

- Waits on: T3
- Files: DESIGN.md (edit: Console Log pattern line), .grimoire/mockups/ (delete)
- Verify: `git diff --stat` shows only DESIGN.md

## Review focus

- Grouping correctness when buffer evicts early lines of a request: covered by T1
- Clear without confirm / hard-coded colors regress: covered by T2
