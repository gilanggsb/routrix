import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  NO_KEY_LABEL,
  apiKeyRows,
  categoryRows,
  dailyRows,
  draftRuleFromPrefix,
  isFindingsEmpty,
  relativeTime,
  ruleRows,
  scalePct,
  segmentsOf,
  toSplit
} from '../src/features/privacy/logic/findings.ts';
import { validateCustomRule } from '../src/features/settings/logic/privacy-pure.ts';

describe('findings shaping', () => {
  it('scales to the maximum and guards zero', () => {
    assert.equal(scalePct(50, 100), 50);
    assert.equal(scalePct(100, 100), 100);
    assert.equal(scalePct(5, 0), 0);
    assert.equal(scalePct(0, 10), 0);
  });

  it('computes segment percents that sum to 100', () => {
    const s = segmentsOf(toSplit({ blocked: 1, redacted: 1, logOnly: 2 }));
    assert.equal(s.blocked + s.redacted + s.logOnly, 100);
    assert.deepEqual(segmentsOf(toSplit(null)), { blocked: 0, redacted: 0, logOnly: 0 });
  });

  it('zero-fills every fixed category and sorts highest first', () => {
    const rows = categoryRows([
      { category: 'email', total: 10, redacted: 10 },
      { category: 'secret', total: 40, blocked: 40 }
    ]);
    assert.equal(rows.length, 9);
    assert.deepEqual(rows.slice(0, 2).map((r) => r.key), ['secret', 'email']);
    assert.equal(rows[0].widthPct, 100);
    assert.equal(rows[1].widthPct, 25);
    assert.equal(rows[8].total, 0);
    assert.ok(/0 findings/.test(rows[8].summary));
    assert.deepEqual(rows.slice(2).map((r) => r.key).sort(),
      ['address', 'card', 'credential', 'ip', 'nik', 'person', 'phone'].sort());
    assert.equal(categoryRows(undefined).length, 9);
  });

  it('keeps top 8 rules sorted and scaled to the max', () => {
    const top = Array.from({ length: 10 }, (_, i) => ({
      ruleId: `r${i}`,
      category: 'secret',
      total: (i + 1) * 10,
      redacted: (i + 1) * 10
    }));
    const rows = ruleRows(top);
    assert.equal(rows.length, 8);
    assert.equal(rows[0].key, 'r9');
    assert.equal(rows[0].widthPct, 100);
    assert.equal(rows[7].key, 'r2');
    assert.deepEqual(ruleRows(undefined), []);
  });

  it('labels the null key and marks deleted keys', () => {
    const rows = apiKeyRows([
      { apiKeyId: 'k1', name: 'Old CI', deleted: true, total: 5, logOnly: 5 },
      { apiKeyId: null, name: 'whatever', deleted: false, total: 9, redacted: 9 }
    ]);
    assert.equal(rows[0].label, NO_KEY_LABEL);
    assert.equal(rows[1].deleted, true);
    assert.equal(rows[1].label, 'Old CI (deleted)');
  });

  it('builds one row per day and fills missing counts with zero', () => {
    const rows = dailyRows([
      { day: '2026-12-21', total: 0 },
      { day: '2026-12-22', total: 4, redacted: 4 },
      { total: 9 }
    ]);
    assert.deepEqual(rows.map((r) => r.day), ['2026-12-21', '2026-12-22']);
    assert.deepEqual(rows[1].split, { total: 4, blocked: 0, redacted: 4, logOnly: 0 });
    assert.deepEqual(dailyRows(undefined), []);
  });

  it('detects empty windows', () => {
    assert.equal(isFindingsEmpty({ total: 0 }), true);
    assert.equal(isFindingsEmpty(undefined), true);
    assert.equal(isFindingsEmpty({ total: 3 }), false);
  });

  it('formats relative time', () => {
    const now = Date.parse('2026-12-23T12:00:00Z');
    assert.equal(relativeTime('2026-12-23T10:00:00Z', now), '2 hours ago');
    assert.equal(relativeTime('2026-12-20T12:00:00Z', now), '3 days ago');
    assert.equal(relativeTime('bad', now), '—');
  });
});

describe('draftRuleFromPrefix', () => {
  it('drafts a valid rule that holds only the prefix', () => {
    const draft = draftRuleFromPrefix('svc_tok_stg_');
    assert.ok(draft);
    assert.equal(draft.keywordsText, 'svc_tok_stg_');
    assert.equal(draft.id, 'svc-tok-stg-key');
    assert.ok(new RegExp(draft.regex).test('svc_tok_stg_Ab3dEf6hIj9l'));
    assert.equal(
      validateCustomRule(
        { id: draft.id, keywords: [draft.keywordsText], regex: draft.regex, category: draft.category, enabled: true },
        []
      ),
      null
    );
  });

  it('rejects short or spaced prefixes', () => {
    assert.equal(draftRuleFromPrefix('ab'), null);
    assert.equal(draftRuleFromPrefix('a b c'), null);
  });
});
