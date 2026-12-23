import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  canDraftFromFinding,
  draftRuleFromFinding,
  validateCustomRule
} from '../src/features/settings/logic/privacy-pure.ts';

function draftFor(value: string, ruleId = 'heuristic-key-shape') {
  const text = `use ${value} here`;
  const start = 4;
  return draftRuleFromFinding(text, { ruleId, start, end: start + value.length });
}

describe('draftRuleFromFinding', () => {
  it('uses the literal prefix as keyword and a shaped regex', () => {
    const value = 'wz_live_Ab3dEf6hIj9lMn2pQr5tUv8x';
    const draft = draftFor(value);
    assert.ok(draft);
    assert.equal(draft.keywordsText, 'wz_live_');
    assert.ok(draft.regex.startsWith('wz_live_'));
    assert.equal(draft.category, 'secret');
    assert.equal(draft.enabled, true);
    assert.equal(draft.id, 'wz-live-key');
    assert.ok(new RegExp(draft.regex).test(value));
  });

  it('keeps nested prefixes and never holds the secret value', () => {
    for (const value of [
      'sk-proj-Ab3dEf6hIj9lMn2pQr5tUv8x',
      'ghp_Ab3dEf6hIj9lMn2pQr5tUv8xYz1234',
      'AKIAIOSFODNN7EXAMPLE',
      'xoxb-1234-5678-AbCdEfGhIjKlMnOp'
    ]) {
      const draft = draftFor(value, 'catalog-x');
      assert.ok(draft, value);
      assert.ok(!draft.keywordsText.includes(value), value);
      assert.ok(!draft.regex.includes(value), value);
      assert.ok(value.startsWith(draft.keywordsText), value);
      assert.ok(new RegExp(draft.regex).test(value), value);
      assert.equal(
        validateCustomRule(
          { id: draft.id, keywords: [draft.keywordsText], regex: draft.regex, category: draft.category, enabled: true },
          []
        ),
        null,
        value
      );
    }
    assert.equal(draftFor('sk-proj-Ab3dEf6hIj9lMn2pQr5tUv8x')?.keywordsText, 'sk-proj-');
    assert.equal(draftFor('ghp_Ab3dEf6hIj9lMn2pQr5tUv8xYz1234')?.keywordsText, 'ghp_');
  });

  it('escapes regex characters in the prefix', () => {
    const draft = draftFor('a.b+Ab3dEf6hIj9lMn2pQr5');
    assert.ok(draft);
    assert.ok(draft.regex.startsWith('a\\.b\\+'));
  });

  it('returns null for values too short or with spaces', () => {
    assert.equal(draftFor('abc'), null);
    assert.equal(draftFor('ab cd efgh'), null);
  });

  it('allows heuristic and catalog findings only', () => {
    assert.equal(canDraftFromFinding({ ruleId: 'heuristic-key-shape' }), true);
    assert.equal(canDraftFromFinding({ ruleId: 'catalog-github-pat' }), true);
    assert.equal(canDraftFromFinding({ ruleId: 'custom-acme' }), false);
    assert.equal(canDraftFromFinding({ ruleId: 'pii-email' }), false);
  });
});
