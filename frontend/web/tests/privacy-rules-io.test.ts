import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  exportRulesFileName,
  exportRulesJson,
  MAX_IMPORT_BYTES,
  parseRulesImport,
  ruleFindingCountText,
  type PrivacyCustomRule
} from '../src/features/settings/logic/privacy-pure.ts';

const RULE: PrivacyCustomRule = {
  id: 'acme-token',
  keywords: ['acme'.padEnd(4, 'x'), 'acme-key'],
  regex: 'acme-[0-9]+',
  category: 'secret',
  enabled: false
};

describe('rules export and import', () => {
  it('round trips the exported rules', () => {
    const result = parseRulesImport(exportRulesJson([RULE, { ...RULE, id: 'second' }]));
    assert.equal(result.ok, true);
    if (result.ok) assert.deepEqual(result.rules, [RULE, { ...RULE, id: 'second' }]);
  });

  it('exports only the custom rules', () => {
    const parsed = JSON.parse(exportRulesJson([RULE]));
    assert.deepEqual(Object.keys(parsed), ['customRules']);
  });

  it('accepts a bare list and defaults enabled to true', () => {
    const { enabled: _enabled, ...bare } = RULE;
    const result = parseRulesImport(JSON.stringify([bare]));
    assert.equal(result.ok && result.rules[0].enabled, true);
  });

  it('reports each bad rule by position without echoing values', () => {
    const secret = 'SUPERSECRETVALUE';
    const text = JSON.stringify({
      customRules: [
        RULE,
        { ...RULE, id: 'Bad Id', regex: secret },
        { ...RULE, id: 'ok-one', keywords: ['ab'] },
        'nope'
      ]
    });
    const result = parseRulesImport(text);
    assert.equal(result.ok, false);
    if (result.ok) return;
    assert.equal(result.errors.length, 3);
    assert.ok(/^Rule 2:/.test(result.errors[0]));
    assert.ok(/^Rule 3: Each keyword/.test(result.errors[1]));
    assert.ok(/^Rule 4:/.test(result.errors[2]));
    assert.ok(!result.errors.join('\n').includes(secret));
  });

  it('rejects wrong shape, bad JSON, duplicates and oversize files', () => {
    assert.deepEqual(parseRulesImport('{"a": SECRET'), {
      ok: false,
      errors: ['File is not valid JSON.']
    });
    assert.equal(parseRulesImport('{"other": []}').ok, false);
    assert.equal(parseRulesImport(JSON.stringify([{ ...RULE, enabled: 'yes' }])).ok, false);
    assert.equal(parseRulesImport(JSON.stringify([{ ...RULE, category: 'nope' }])).ok, false);
    assert.equal(parseRulesImport(JSON.stringify([RULE, RULE])).ok, false);
    assert.equal(parseRulesImport(' '.repeat(MAX_IMPORT_BYTES + 1)).ok, false);
    const many = Array.from({ length: 51 }, (_, i) => ({ ...RULE, id: `r${i}` }));
    assert.equal(parseRulesImport(JSON.stringify(many)).ok, false);
  });

  it('names the file by date', () => {
    assert.equal(
      exportRulesFileName(new Date('2026-12-23T10:00:00Z')),
      'routrix-custom-rules-2026-12-23.json'
    );
  });
});

describe('ruleFindingCountText', () => {
  it('reads the custom- key, zero when absent, dash when unavailable', () => {
    assert.equal(ruleFindingCountText({ 'custom-acme-token': 42 }, 'acme-token'), '42');
    assert.equal(ruleFindingCountText({}, 'acme-token'), '0');
    assert.equal(ruleFindingCountText(null, 'acme-token'), '—');
  });
});
