import assert from 'node:assert/strict';
import { it as test } from 'node:test';
import {
  countUnsavedChanges,
  buildDraftPayload,
  defaultPrivacyFirewall,
  draftsFromSaved,
  mergeDraftsOnReload,
  type MergedDrafts
} from '../src/features/settings/logic/privacy-pure.ts';

function withoutNer(config: ReturnType<typeof defaultPrivacyFirewall>): MergedDrafts {
  const { ner: _ner, ...rest } = draftsFromSaved(config);
  return rest;
}

test('untouched groups follow the new saved policy', () => {
  const baseline = defaultPrivacyFirewall();
  const next = { ...baseline, onGuardFailure: 'fail_open' as const, disabledRules: ['a'] };
  const merged = mergeDraftsOnReload(baseline, next, withoutNer(baseline));
  assert.equal(merged.guard, 'fail_open');
  assert.deepEqual(merged.controls.disabledRules, ['a']);
});

test('an edited group is kept', () => {
  const baseline = defaultPrivacyFirewall();
  const draft = withoutNer(baseline);
  draft.guard = 'fail_open';
  const next = { ...baseline, onGuardFailure: 'fail_closed' as const };
  const merged = mergeDraftsOnReload(baseline, { ...next, ruleActions: { x: 'block' } }, draft);
  assert.equal(merged.guard, 'fail_open');
  assert.deepEqual(merged.actionRows, [{ id: 'x', action: 'block' }]);
});

test('mixed groups: edited stays, untouched updates', () => {
  const baseline = defaultPrivacyFirewall();
  const draft = withoutNer(baseline);
  draft.controls = { disabledRules: ['mine'], allowlist: { literals: [], regex: [] } };
  const next = { ...baseline, categories: { ...baseline.categories, email: 'block' as const } };
  const merged = mergeDraftsOnReload(baseline, next, draft);
  assert.deepEqual(merged.controls.disabledRules, ['mine']);
  assert.equal(merged.categories.email, 'block');
});

test('saving the draft itself ends with no unsaved changes', () => {
  const baseline = defaultPrivacyFirewall();
  const draft = withoutNer(baseline);
  draft.guard = 'fail_open';
  draft.actionRows = [{ id: 'r1', action: 'block' }];
  const saved = buildDraftPayload(baseline.mode, draft.categories, draft);
  const merged = mergeDraftsOnReload(baseline, saved, draft);
  const payload = buildDraftPayload(saved.mode, merged.categories, merged);
  assert.equal(countUnsavedChanges(saved, payload), 0);
});
