import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  CREDENTIALS_LABEL,
  groupByAction,
  ownActionRuleIds,
  presetThresholds,
  ruleDiffByCategory,
  sameNerConfig,
  sensitivityPreset
} from '../src/features/privacy/logic/privacy-summary.ts';
import {
  clonePrivacyNer,
  countUnsavedChanges,
  defaultPrivacyFirewall,
  defaultPrivacyNer
} from '../src/features/settings/logic/privacy-pure.ts';

describe('groupByAction', () => {
  const cats = { ...defaultPrivacyFirewall().categories, email: 'redact', person: 'block', address: 'redact' } as const;

  it('skips name and address types when NER is off', () => {
    const groups = groupByAction({ ...cats }, false);
    const all = [...groups.block, ...groups.redact, ...groups.log_only];
    assert.ok(!all.includes('Person name'));
    assert.ok(!all.includes('Address'));
    assert.ok(groups.redact.includes('Email'));
  });

  it('lists name and address types when NER is on', () => {
    const groups = groupByAction({ ...cats }, true);
    assert.ok(groups.block.includes('Person name'));
    assert.ok(groups.redact.includes('Address'));
  });

  it('always puts Routrix credentials first in Block', () => {
    for (const nerOn of [true, false]) {
      assert.equal(groupByAction({ ...cats, credential: 'log_only' }, nerOn).block[0], CREDENTIALS_LABEL);
    }
  });
});

describe('sensitivity presets', () => {
  it('Balanced is the default thresholds', () => {
    assert.deepEqual(presetThresholds('balanced'), defaultPrivacyNer().thresholds);
  });

  it('moves by 0.15 and stays in the valid range', () => {
    assert.deepEqual(presetThresholds('fewer'), { person: 0.65, address: 0.45 });
    assert.deepEqual(presetThresholds('more'), { person: 0.35, address: 0.15 });
    for (const preset of ['fewer', 'balanced', 'more'] as const) {
      const { person, address } = presetThresholds(preset);
      for (const value of [person, address]) assert.ok(value >= 0.1 && value <= 0.95);
    }
  });

  it('round-trips every preset', () => {
    for (const preset of ['fewer', 'balanced', 'more'] as const) {
      assert.equal(sensitivityPreset(presetThresholds(preset)), preset);
    }
  });

  it('shows saved non-preset values as custom and clone keeps them', () => {
    const custom = { person: 0.45, address: 0.15 };
    assert.equal(sensitivityPreset(custom), 'custom');
    const kept = clonePrivacyNer({ ...defaultPrivacyNer(), thresholds: custom });
    assert.deepEqual(kept.thresholds, custom);
    assert.equal(sensitivityPreset(kept.thresholds), 'custom');
  });
});

describe('NER drafts', () => {
  it('compares NER settings', () => {
    assert.ok(sameNerConfig(defaultPrivacyNer(), defaultPrivacyNer()));
    assert.ok(!sameNerConfig(defaultPrivacyNer(), { ...defaultPrivacyNer(), concurrency: 1 }));
  });

  it('counts enabled, sensitivity and memory as unsaved changes', () => {
    const saved = defaultPrivacyFirewall();
    const draft = { ...saved, ner: { ...defaultPrivacyNer(), enabled: true, thresholds: presetThresholds('more'), concurrency: 1 } };
    assert.equal(countUnsavedChanges(saved, draft), 3);
    assert.equal(countUnsavedChanges(saved, { ...saved, ner: defaultPrivacyNer() }), 0);
  });
});

describe('rule exceptions', () => {
  it('merges rule action ids and disabled rules without blanks or repeats', () => {
    assert.deepEqual(ownActionRuleIds(['a', ' ', 'b'], ['b', 'c']), ['a', 'b', 'c']);
  });

  it('counts per type and skips unknown ids', () => {
    const map: Record<string, string> = { a: 'email', b: 'email', c: 'secret' };
    assert.deepEqual(ruleDiffByCategory(['a', 'b', 'c', 'zzz'], (id) => map[id]), { email: 2, secret: 1 });
  });
});
