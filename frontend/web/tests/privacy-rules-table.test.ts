import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  applyRuleChoice,
  choiceOf,
  countChanged,
  filterRules,
  findingCountText,
  mergeRuleList,
  paginate,
  type ServerRule
} from '../src/features/privacy/logic/rules-table.ts';

const SERVER: ServerRule[] = [
  { id: 'pii-email', category: 'email', source: 'builtin', locked: false },
  { id: 'catalog-github-pat', category: 'secret', source: 'catalog', locked: false },
  { id: 'routrix-known-credential', category: 'credential', source: 'builtin', locked: true },
  { id: 'custom-old', category: 'secret', source: 'custom', locked: false }
];
const CUSTOM = [{ id: 'acme', keywords: ['acme'], regex: 'acme-[0-9]+', category: 'secret' as const, enabled: true }];
const NO_CONTROLS = { disabledRules: [], allowlist: { literals: ['keep'], regex: [] } };

describe('rules table list', () => {
  it('puts draft custom rules first and drops saved custom rules from the server list', () => {
    const items = mergeRuleList(SERVER, CUSTOM, []);
    assert.deepEqual(items.map((i) => i.key), ['custom-acme', 'pii-email', 'catalog-github-pat', 'routrix-known-credential']);
    assert.equal(items[0].name, 'acme');
    assert.equal(items[0].source, 'custom');
  });

  it('keeps ids with an own action that the list does not know', () => {
    const items = mergeRuleList(SERVER, [], ['catalog-gone', 'pii-email', 'weird']);
    assert.deepEqual(items.slice(-2).map((i) => [i.key, i.source, i.category]), [
      ['catalog-gone', 'catalog', ''],
      ['weird', 'unknown', '']
    ]);
  });
});

describe('rules table choice', () => {
  const disabled = new Set(['pii-email']);
  const actions = new Map([['catalog-github-pat', 'block' as const], ['pii-email', 'redact' as const]]);

  it('reads off, own action or default; off wins', () => {
    assert.equal(choiceOf('pii-email', disabled, actions), 'off');
    assert.equal(choiceOf('catalog-github-pat', disabled, actions), 'block');
    assert.equal(choiceOf('other', disabled, actions), 'default');
  });

  it('filters by search, data type and changed only, and counts changes', () => {
    const items = mergeRuleList(SERVER, CUSTOM, []);
    const choice = (key: string) => choiceOf(key, disabled, actions);
    assert.equal(countChanged(items, choice), 2);
    const base = { query: '', category: '', changedOnly: false };
    assert.equal(filterRules(items, base, choice).length, 4);
    assert.deepEqual(filterRules(items, { ...base, query: ' GITHUB ' }, choice).map((i) => i.key), ['catalog-github-pat']);
    assert.deepEqual(filterRules(items, { ...base, category: 'secret' }, choice).map((i) => i.key), ['custom-acme', 'catalog-github-pat']);
    assert.deepEqual(
      filterRules(items, { ...base, changedOnly: true, category: 'email' }, choice).map((i) => i.key),
      ['pii-email']
    );
  });
});

describe('applyRuleChoice', () => {
  it('Off goes to disabledRules and clears an own action', () => {
    const next = applyRuleChoice(NO_CONTROLS, [{ id: 'catalog-a', action: 'block' }], 'catalog-a', 'off');
    assert.deepEqual(next.controls.disabledRules, ['catalog-a']);
    assert.deepEqual(next.rows, []);
    assert.deepEqual(next.controls.allowlist.literals, ['keep']);
  });

  it('an action goes to ruleActions and clears Off; default clears both', () => {
    const off = { ...NO_CONTROLS, disabledRules: ['catalog-a', 'x'] };
    const acted = applyRuleChoice(off, [{ id: 'y', action: 'log_only' }], 'catalog-a', 'redact');
    assert.deepEqual(acted.controls.disabledRules, ['x']);
    assert.deepEqual(acted.rows, [{ id: 'y', action: 'log_only' }, { id: 'catalog-a', action: 'redact' }]);
    const cleared = applyRuleChoice(acted.controls, acted.rows, 'catalog-a', 'default');
    assert.deepEqual(cleared.rows, [{ id: 'y', action: 'log_only' }]);
    assert.deepEqual(cleared.controls.disabledRules, ['x']);
  });
});

describe('findingCountText', () => {
  it('shows a dash without data, zero for a missing key', () => {
    assert.equal(findingCountText(null, 'pii-email'), '—');
    assert.equal(findingCountText({}, 'pii-email'), '0');
    assert.equal(findingCountText({ 'pii-email': 7 }, 'pii-email'), '7');
  });
});

describe('paginate', () => {
  const rows = Array.from({ length: 23 }, (_, i) => i);
  it('returns one empty page for no rows', () => {
    assert.deepEqual(paginate([], 1, 10), { rows: [], page: 1, pages: 1, from: 0, to: 0, total: 0 });
  });
  it('fits exactly ten rows on one page', () => {
    const r = paginate(rows.slice(0, 10), 1, 10);
    assert.equal(r.pages, 1);
    assert.equal(r.rows.length, 10);
  });
  it('puts the eleventh row on page two', () => {
    const r = paginate(rows.slice(0, 11), 2, 10);
    assert.deepEqual(r.rows, [10]);
    assert.equal(r.from, 11);
    assert.equal(r.to, 11);
  });
  it('clamps a page past the end to the last page, and below 1 to 1', () => {
    assert.equal(paginate(rows, 9, 10).page, 3);
    assert.deepEqual(paginate(rows, 9, 10).rows, [20, 21, 22]);
    assert.equal(paginate(rows, 0, 10).page, 1);
  });
});
