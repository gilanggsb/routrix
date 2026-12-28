import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { buildChangeList } from '../src/features/privacy/logic/privacy-change-list.ts';
import { presetThresholds } from '../src/features/privacy/logic/privacy-summary.ts';
import {
  clonePrivacyNer,
  defaultPrivacyFirewall,
  type PrivacyFirewallConfig
} from '../src/features/settings/logic/privacy-pure.ts';

function saved(): PrivacyFirewallConfig {
  return { ...defaultPrivacyFirewall(), ner: clonePrivacyNer() };
}

describe('buildChangeList', () => {
  it('is empty when nothing changed', () => {
    assert.deepEqual(buildChangeList(saved(), saved()), []);
  });

  it('lists a picked mode from the saved preset', () => {
    assert.deepEqual(buildChangeList(saved(), saved(), 'redact'), ['Mode: Log only -> Redact']);
  });

  it('lists category changes with labels', () => {
    const draft = saved();
    draft.categories = { ...draft.categories, email: 'redact', ip: 'block' };
    assert.deepEqual(buildChangeList(saved(), draft), [
      'Email: Log only -> Redact',
      'IP address: Log only -> Block'
    ]);
  });

  it('lists the model switch, sensitivity and memory', () => {
    const draft = saved();
    draft.ner = { ...clonePrivacyNer(), enabled: true, thresholds: presetThresholds('more'), concurrency: 1 };
    assert.deepEqual(buildChangeList(saved(), draft), [
      'Names and addresses: on',
      'Sensitivity: Balanced -> Catch more',
      'Memory: Faster -> Lower memory'
    ]);
  });

  it('groups rule actions and Off rules into one count', () => {
    const draft = saved();
    draft.ruleActions = { 'catalog-github-pat': 'block' };
    draft.disabledRules = ['pii-email'];
    assert.deepEqual(buildChangeList(saved(), draft), ['2 rule actions']);
    draft.disabledRules = [];
    assert.deepEqual(buildChangeList(saved(), draft), ['1 rule action']);
  });

  it('counts added and removed Always allow entries', () => {
    const before = saved();
    before.allowlist = { literals: ['a'], regex: [] };
    const draft = saved();
    draft.allowlist = { literals: ['b', 'c'], regex: ['^x'] };
    assert.deepEqual(buildChangeList(before, draft), ['Always allow: 3 added, 1 removed']);
  });

  it('lists the guard failure setting', () => {
    const draft = saved();
    draft.onGuardFailure = 'fail_open';
    assert.deepEqual(buildChangeList(saved(), draft), ['If checking fails: Stop the request -> Send it anyway']);
  });

  it('counts custom rules added, changed and removed', () => {
    const rule = (id: string, regex: string) => ({
      id,
      keywords: ['abc'],
      regex,
      category: 'secret' as const,
      enabled: true
    });
    const before = saved();
    before.customRules = [rule('a', 'x'), rule('b', 'y')];
    const draft = saved();
    draft.customRules = [rule('a', 'z'), rule('c', 'y')];
    assert.deepEqual(buildChangeList(before, draft), ['Custom rules: 1 added, 1 changed, 1 removed']);
  });
});
