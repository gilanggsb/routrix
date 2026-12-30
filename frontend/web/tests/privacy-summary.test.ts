import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  CREDENTIALS_LABEL,
  groupByAction,
  ownActionRuleIds,
  ruleDiffByCategory
} from '../src/features/privacy/logic/privacy-summary.ts';
import {
  buildDraftPayload,
  countUnsavedChanges,
  defaultPrivacyFirewall,
  draftsFromSaved,
  extractPrivacyFirewallConfig
} from '../src/features/settings/logic/privacy-pure.ts';

describe('groupByAction', () => {
  const cats = { ...defaultPrivacyFirewall().categories, email: 'redact', person: 'block', address: 'redact' } as const;

  it('lists addresses and never lists person names', () => {
    const groups = groupByAction({ ...cats });
    assert.ok(groups.redact.includes('Address'));
    assert.ok(groups.redact.includes('Email'));
    assert.ok(![...groups.block, ...groups.redact, ...groups.log_only].includes('Person name'));
  });

  it('always puts Routrix credentials first in Block', () => {
    assert.equal(groupByAction({ ...cats, credential: 'log_only' }).block[0], CREDENTIALS_LABEL);
  });
});

describe('saved policy with old model settings', () => {
  const stored = {
    mode: 'log_only',
    categories: { ...defaultPrivacyFirewall().categories, person: 'redact' },
    ner: { enabled: true, thresholds: { person: 0.9, address: 'bad' }, concurrency: 1 }
  };

  it('loads, is not an unsaved change, and saves without ner but with the person action', () => {
    const saved = extractPrivacyFirewallConfig({ privacyFirewall: stored });
    const drafts = draftsFromSaved(saved);
    const payload = buildDraftPayload(saved.mode, drafts.categories, drafts);
    assert.ok(!('ner' in saved));
    assert.ok(!('ner' in payload));
    assert.equal(payload.categories.person, 'redact');
    assert.equal(countUnsavedChanges(saved, payload), 0);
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
