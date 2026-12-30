---
status: done
created: 2026-12-28
---

# Usage page + Local Chat UX polish

Goal: make the Usage page and Local Chat feel clear and consistent with DESIGN.md (dark navy, `--rx-*` tokens only). No backend change. Branch: `feat/local-chat-usage-tool` (user asked to stay on this branch).

Design source: DESIGN.md (follow, no new style). Verify each task at 375 px and 1440 px.

## Problems found (audit 2026-12-28)

Usage
- Settings card "Local Chat Usage Access" sits on top, above all data; status shown twice (badge + select); 2-option dropdown plus a separate Save button.
- Details tab has two tables, two refresh buttons, two paginations.
- Section titles hidden (sr-only) on chart and breakdown; table header styles differ.
- ~106 color literals in UsagePage.css, 13 in ProviderTopology; three different breakpoints.

Local Chat
- Name mismatch: "Gateway Chat Playground" vs "Local Chat".
- "Attach usage" sits in the settings row (per-message action among config); it disappears with no hint when access is off; "on" state is weak.
- Chat pane fixed height (clamp 19–26rem); thread looks like a log (all turns full-width boxes).
- Status dot always green; empty state one muted line; "Send Chat" label; tip bar repeats Stream state.
- Approval card text uses jargon; color literals (#f87171, sky tints).

## Tasks

### [x] U1. Usage access card: compact and out of the way
- Files: features/usage/ui/ChatUsageAccessCard.svelte, UsagePage.svelte, UsagePage.css
- Change: one switch that saves on change (no dropdown, no Save button), one status, short plain text. Move the card below the data (end of Overview) or into a collapsible "Local Chat access" row next to the toolbar.
- Accept: toggle persists (GET /api/settings), no duplicate status, data is first on screen; unit tests pass.
- CODER: native

### [x] U2. Usage layout and tokens
- Files: UsagePage.svelte, UsagePage.css, DailyUsageChart.svelte, UsageBreakdown.svelte, ProviderTopology.svelte, UsageHistoryTable.svelte, RequestDetailsPanel.svelte
- Change: visible section titles; one header style for tables; Details tab = one table with one refresh and one pagination (history table as a sub-tab or collapsed); replace color literals with `--rx-*` tokens; one breakpoint set.
- Accept: no hex/rgba literal left in these files except via tokens; check passes; 375/1440 screenshots OK.
- CODER: opencode (many files)

### [x] C1. Local Chat header and controls
- Files: features/dashboard/ui/DashboardChatPanel.svelte, DashboardChatPanel.css, ChatComposer.svelte
- Change: title "Local Chat"; move "Attach usage" into the composer as a clear toggle chip (filled when on); when access is off show a disabled chip with a link "Turn on in Usage"; "Send" label; drop the tip bar duplicate.
- Accept: attach state readable at a glance; link goes to /dashboard/usage; unit tests pass.
- CODER: native

### [x] C2. Local Chat thread
- Files: ChatThreadPane.svelte, DashboardChatPanel.css
- Change: pane grows with the viewport; user turns right-aligned bubbles, assistant left; tool chips grouped and collapsible ("Read usage ×N"); approval card in plain words with equal-weight Allow/Deny; status dot reflects real state; better empty state with 2–3 example prompts (usage ones when attached); aria-live only on the streaming message; tokens instead of literals.
- Accept: 375/1440 screenshots OK; approval flow still works live; unit tests pass.
- CODER: native

## Rulings
- Stayed on `feat/local-chat-usage-tool` (user).
- U2 ran on opencode, ended OPENCODE_FAILED after fix-round timeouts; user switched it to native; the last e2e helper call was added by hand.
- C1: the section h2 became a screen-reader-only "Chat controls" so the page h1 "Local Chat" is the only visible title. Compare mode keeps separate A/B usage chips (existing behaviour).
- Visual check 2026-12-28 at 1440 and 375 px: Usage and Local Chat OK. At 375 px the sticky composer covered the thread; fixed by making it static under 820 px.
- Live chat check: user bubble, error dot and "Usage attached" chip seen. The new approval card text was not seen live because the upstream combo returned 502 on both tries (known upstream issue); covered by code review only.
- Playwright not run: `make dev` holds port 20127, and the suite already failed before this plan (`$app/state`).
