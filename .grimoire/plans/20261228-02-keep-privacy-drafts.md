<!-- plan
status: done
phase: 1 of 1
-->
# Plan: Keep unsaved privacy drafts after a reload

**Goal:** Unsaved privacy card edits survive a NER toggle or other privacyFirewall save that reloads settings.
**Branch:** fix/per-action-busy (same branch). One commit per task, no push.
**Approach:** 3-way merge per draft group on reload: keep the draft if the user changed it, else take the new saved value. Rejected: block NER toggle while drafts are dirty (worse UX).
**Out of scope:** rule shortcut discard (already announced in its copy, rule-shortcut.ts:69).

## Tasks

### [ ] D1. Merge drafts on reload (native, single agent)
- Files: settings/logic/privacy-drafts.ts (helper `mergeDraftsOnReload(baseline, nextSaved, draft)`), settings/state/privacy-card-state.svelte.ts:80-103 (non-reactive baseline; effect uses helper; modeDialog reset only when mode changed).
- Groups: categories, rules, controls, actionRows, guard. Each group: draft equals draftsFromSaved(baseline) → take next saved; else keep draft.
- Test: new tests/privacy-draft-merge.test.ts in test:unit: untouched group updates; edited group kept; mixed groups.

### [ ] D2. NER threshold drafts survive reload (native, single agent)
- Dropped: NER was removed by 20261230-01-remove-ner.
- Files: settings/ui/PrivacyFirewallCard.svelte:88 (`{#if loading}` only before first load, `hasLoaded`), privacy/state/ner-state.svelte.ts:76-81 (reset threshold drafts only when saved threshold values change, keyed on primitives, and only if not dirty).
- Test: extend tests/privacy-ner.test.ts for the reset rule.

## Verify
- `cd frontend/web && npm run check && npm run test:unit && npm run build` pass.
- Manual: edit a category, toggle NER, draft and unsaved count stay.
