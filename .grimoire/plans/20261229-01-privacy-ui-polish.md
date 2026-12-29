---
status: done
branch: feat/privacy-page-revamp (follow-up commits)
---
# Privacy page UI polish (user feedback 2026-12-29)

## Tasks

### [x] P1. NER box full width
- CODER: native
- Files: src/features/privacy/ui/NerRow.svelte (:150 `max-width: 46rem`)
- Goal: "Also look for names and addresses" box spans the card width.
- Accept: box right edge aligns with card content edge at 1440 and 375 px.

### [x] P2. Select arrow spacing, app-wide
- CODER: native
- Files: src/features/dashboard/components/DashboardShell.css (:368-387), plus a global select rule so selects outside `.rx-field` (RulesToolbar, RulesTable td) match.
- Goal: custom chevron (appearance:none + SVG background) with ~0.75rem gap from the right edge; padding-right reserves room so text never runs under it.
- Accept: every select on Privacy, Settings, Keys shows the same chevron with equal gap; text ellipsis stops before the chevron; focus ring unchanged.

### [x] P3. Rules table: 10 rows per page
- CODER: native
- Files: src/features/privacy/ui/RulesTable.svelte (replace PAGE=50 + "Show more"), src/features/privacy/logic/rules-table.ts (pure `paginate(rows, page, size)`), tests/privacy-rules-table.test.ts, tests/privacy-firewall-rules-table-ui.spec.ts.
- Goal: Prev/Next pager with "1–10 of N" and page buttons; filters/search work on all rules; page resets to 1 when a filter changes; page clamps when rows shrink.
- Accept: unit tests for paginate edges (0 rows, exact 10, 11, last page clamp); e2e: 11+ rules show 10, Next shows the rest, typing a search returns to page 1. RulesTable stays ≤ ~300 lines (extract a small RulesPager.svelte if needed).

## Checks
make check, make test-unit, e2e tests/privacy, screenshots 1440/375.

## Result
make check 0 errors, unit 386, e2e privacy 82 (2 Try-it drawer tests flaked once under load, passed on rerun alone and in full rerun).
