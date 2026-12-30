import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { defaultPrivacyFirewall, recommendedPrivacyPreset } from '../src/features/settings/logic/privacy-pure.ts';
import {
  addDisabledRule,
  buildPrivacyPolicyPayload,
  globalPolicySummary,
  overrideDraftFrom,
  privacyStateFromKey,
  removeDisabledRule
} from '../src/features/keys/logic/privacy-override.ts';

describe('key privacy override draft', () => {
  it('null override means global choice, draft starts from the global policy', () => {
    const global = recommendedPrivacyPreset('redact');
    const state = privacyStateFromKey(null, global);
    assert.equal(state.choice, 'global');
    assert.equal(state.draft.mode, 'redact');
    assert.equal(state.draft.categories.email, 'redact');
    assert.equal(state.draft.categories.ip, 'log_only');
  });

  it('override fields win, missing fields fall back to global', () => {
    const global = recommendedPrivacyPreset('redact');
    const draft = overrideDraftFrom(
      { mode: 'off', categories: { email: 'block' }, disabledRules: ['catalog-a'] },
      global
    );
    assert.equal(draft.mode, 'off');
    assert.equal(draft.categories.email, 'block');
    assert.equal(draft.categories.phone, 'redact');
    assert.deepEqual(draft.disabledRules, ['catalog-a']);
    assert.equal(draft.onGuardFailure, 'fail_closed');
    assert.equal(privacyStateFromKey({ mode: 'off' }, global).choice, 'override');
  });

  it('ignores invalid values in an override', () => {
    const draft = overrideDraftFrom(
      { mode: 'weird', categories: { email: 'nope' }, ruleActions: { x: 'bad', y: 'block' } },
      recommendedPrivacyPreset('redact')
    );
    assert.equal(draft.mode, 'redact');
    assert.equal(draft.categories.email, 'redact');
    assert.deepEqual(draft.ruleActions, { y: 'block' });
  });
});

describe('key privacy override payload', () => {
  const global = recommendedPrivacyPreset('redact');

  it('override sends only override fields and a locked credential block', () => {
    const draft = overrideDraftFrom({ mode: 'log_only', onGuardFailure: 'fail_open' }, global);
    const payload = buildPrivacyPolicyPayload('override', draft, null);
    assert.ok(payload);
    assert.equal(payload.mode, 'log_only');
    assert.equal(payload.onGuardFailure, 'fail_open');
    assert.equal(payload.categories?.credential, 'block');
    assert.deepEqual(Object.keys(payload).sort(), [
      'categories',
      'disabledRules',
      'mode',
      'onGuardFailure'
    ]);
    assert.equal(Object.keys(payload.categories ?? {}).length, 9);
    assert.equal(payload.categories?.person, 'log_only');
    assert.equal(payload.categories?.address, 'log_only');
  });

  it('keeps ruleActions only when the key already overrides them', () => {
    const stored = { mode: 'redact', ruleActions: { 'catalog-x': 'log_only' } };
    const draft = overrideDraftFrom(stored, global);
    const payload = buildPrivacyPolicyPayload('override', draft, stored);
    assert.deepEqual(payload?.ruleActions, { 'catalog-x': 'log_only' });
  });

  it('global clears an existing override with null', () => {
    const draft = overrideDraftFrom(null, global);
    assert.equal(buildPrivacyPolicyPayload('global', draft, { mode: 'off' }), null);
  });

  it('global with no existing override leaves the field out', () => {
    const draft = overrideDraftFrom(null, global);
    assert.equal(buildPrivacyPolicyPayload('global', draft, null), undefined);
    assert.equal(buildPrivacyPolicyPayload('global', draft, undefined), undefined);
  });
});

describe('key privacy disabled rules and summary', () => {
  const draft = overrideDraftFrom(null, defaultPrivacyFirewall());

  it('adds, rejects duplicates and credential rule, and removes', () => {
    const added = addDisabledRule(draft, '  catalog-slack-bot-token ');
    assert.equal(added.error, null);
    assert.deepEqual(added.draft?.disabledRules, ['catalog-slack-bot-token']);
    const again = addDisabledRule(added.draft!, 'catalog-slack-bot-token');
    assert.equal(again.draft, null);
    assert.ok(/already disabled/.test(again.error ?? ''));
    const reserved = addDisabledRule(draft, 'routrix-known-credential');
    assert.ok(/cannot be disabled/.test(reserved.error ?? ''));
    assert.ok(/Enter a rule id/.test(addDisabledRule(draft, '  ').error ?? ''));
    assert.deepEqual(removeDisabledRule(added.draft!, 'catalog-slack-bot-token').disabledRules, []);
    assert.deepEqual(draft.disabledRules, []);
  });

  it('summarizes the global policy', () => {
    assert.equal(globalPolicySummary({ ...defaultPrivacyFirewall(), mode: 'off' }), 'Off');
    assert.equal(globalPolicySummary(defaultPrivacyFirewall()), 'Log only');
    const rec = recommendedPrivacyPreset('redact');
    rec.categories.nik = 'block';
    assert.equal(globalPolicySummary(rec), 'Custom, blocks nik');
    assert.equal(globalPolicySummary(recommendedPrivacyPreset('log_only')), 'Recommended');
  });
});
