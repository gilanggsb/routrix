import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { extractResponseSummary } from '../src/features/usage/logic/detail-blocks.ts';
import {
  extractPrivacyBadgeInfo,
  formatGuardErrorTitle,
  formatPrivacyBadgeTitle,
  pickPrivacyChip
} from '../src/features/settings/logic/privacy-pure.ts';

describe('request detail response summary', () => {
  it('extractResponseSummary parses full, partial, restore-only, and old rows', () => {
    const val = (rows: Array<{ label: string; value: string }> | null, label: string) =>
      rows?.find((r) => r.label === label)?.value;

    const full = extractResponseSummary({
      response: {
        status: 200,
        stream: true,
        finishReason: 'stop',
        usage: { prompt: 10, completion: 20, cached: 5 },
        latencyMs: 900,
        firstByteMs: 120
      },
      privacy: { restore: { restored: 3, unresolved: 1, restoreInvalid: 0, nearMiss: 0 } }
    });
    assert.equal(val(full, 'Status'), 'HTTP 200');
    assert.equal(val(full, 'Finish reason'), 'stop');
    assert.equal(val(full, 'Tokens'), '10 / 20 / 5');
    assert.equal(val(full, 'Latency'), '900 ms · first byte 120 ms');
    assert.equal(val(full, 'Stream'), 'yes');
    assert.equal(val(full, 'Restore'), '3 restored / 1 unresolved / 0 invalid');

    const partial = extractResponseSummary({
      response: { status: 200, stream: false, finishReason: null, usage: null, latencyMs: 40, firstByteMs: null }
    });
    assert.equal(val(partial, 'Finish reason'), '—');
    assert.equal(val(partial, 'Tokens'), '—');
    assert.equal(val(partial, 'Latency'), '40 ms');
    assert.equal(val(partial, 'Stream'), 'no');
    assert.equal(val(partial, 'Restore'), undefined);

    const restoreOnly = extractResponseSummary({
      privacy: { restore: { restored: 1, unresolved: 0, restoreInvalid: 2 } }
    });
    assert.deepEqual(restoreOnly?.map((r) => r.label), ['Restore']);

    assert.equal(extractResponseSummary({ request: {} }), null);
    assert.equal(extractResponseSummary(null), null);
  });
});

describe('privacy badge extraction', () => {
  it('extracts privacy badge count for Usage rows and returns null when absent', () => {
    assert.equal(extractPrivacyBadgeInfo(null), null);
    assert.equal(extractPrivacyBadgeInfo({ request: {} }), null);

    const badge = extractPrivacyBadgeInfo({
      privacy: {
        mode: 'block',
        findings: { 'email:basic': 2, 'credential:gateway': 1 },
        blocked: true,
        scanMs: 4
      }
    });
    assert.deepEqual(badge, {
      mode: 'block',
      count: 3,
      blocked: true,
      scanMs: 4,
      findings: { 'email:basic': 2, 'credential:gateway': 1 },
      redacted: 0,
      restore: null,
      shadow: null,
      guardError: null
    });
    assert.ok(badge && formatPrivacyBadgeTitle(badge).includes('Findings: 3'));
  });

  it('reads an old detail with nerPartial without a partial note', () => {
    const badge = extractPrivacyBadgeInfo({
      privacy: { mode: 'redact', findings: { 'person:ner-person': 1, 'address:ner-address': 1 }, nerPartial: true }
    });
    assert.ok(badge && !('nerPartial' in badge));
    const title = formatPrivacyBadgeTitle(badge);
    assert.ok(!title.includes('partial'));
    assert.ok(title.includes('Person name (1)') && title.includes('Address (1)'));
  });

  it('still shows a stored detector_failed guard error', () => {
    const badge = extractPrivacyBadgeInfo({
      privacy: {
        mode: 'redact',
        findings: {},
        guardError: { stage: 'scan', reason: 'detector_failed', field: '', category: null }
      }
    });
    assert.equal(pickPrivacyChip(badge)?.label, 'privacy error · scan/detector_failed');
  });

  it('extracts redact, restore, shadow and guard error fields', () => {
    const badge = extractPrivacyBadgeInfo({
      privacy: {
        mode: 'redact',
        findings: { 'email:regex': 2 },
        blocked: false,
        scanMs: 1,
        redacted: 2,
        restore: { restored: 2, unresolved: 1, nearMiss: 0, restoreInvalid: 0 },
        shadow: { ok: false, reason: 'roundtrip_mismatch', stage: 'redact', field: 'messages[0]', category: 'email' },
        guardError: { stage: 'request', reason: 'rescan_found_value', field: 'messages[0].content', category: 'card' }
      }
    });
    assert.ok(badge);
    assert.equal(badge.redacted, 2);
    assert.deepEqual(badge.restore, { restored: 2, unresolved: 1 });
    assert.deepEqual(badge.shadow, { ok: false, stage: 'redact', reason: 'roundtrip_mismatch' });
    assert.deepEqual(badge.guardError, {
      stage: 'request',
      reason: 'rescan_found_value',
      field: 'messages[0].content',
      category: 'card'
    });
    const title = formatPrivacyBadgeTitle(badge);
    assert.ok(title.includes('Redacted: 2') && title.includes('Restored: 2') && title.includes('Unresolved: 1'));
    assert.ok(title.includes('Shadow check failed: redact/roundtrip_mismatch'));
    assert.equal(
      formatGuardErrorTitle(badge.guardError!),
      'Stage: request · Reason: rescan_found_value · Field: messages[0].content · Category: card'
    );
  });

  it('ignores malformed redact fields and treats a null category as absent', () => {
    const badge = extractPrivacyBadgeInfo({
      privacy: {
        mode: 'log_only',
        redacted: 'x',
        restore: 5,
        shadow: { ok: 'yes' },
        guardError: { stage: 's', reason: 'r', field: '', category: null }
      }
    });
    assert.ok(badge);
    assert.equal(badge.redacted, 0);
    assert.equal(badge.restore, null);
    assert.equal(badge.shadow, null);
    assert.equal(formatGuardErrorTitle(badge.guardError!), 'Stage: s · Reason: r');
  });

});

describe('pickPrivacyChip', () => {
  const base = { mode: 'redact', findings: { 'email:regex': 2 }, blocked: false, scanMs: 1 };
  const pick = (privacy: Record<string, unknown>) =>
    pickPrivacyChip(extractPrivacyBadgeInfo({ privacy: { ...base, ...privacy } }));

  it('returns null for missing privacy or 0 findings', () => {
    assert.equal(pickPrivacyChip(null), null);
    assert.equal(pick({ findings: {}, shadow: { ok: true } }), null);
  });

  it('prefers guard error over everything', () => {
    const chip = pick({
      blocked: true,
      redacted: 2,
      shadow: { ok: false, stage: 's', reason: 'r' },
      guardError: { stage: 'request', reason: 'rescan_found_value', field: 'f', category: null }
    });
    assert.equal(chip?.tone, 'danger');
    assert.equal(chip?.label, 'privacy error · request/rescan_found_value');
    assert.equal(chip?.isError, true);
    assert.ok(chip?.title.includes('Stage: request'));
  });

  it('prefers blocked over redacted and shadow', () => {
    const chip = pick({ blocked: true, redacted: 2, shadow: { ok: false, stage: 's', reason: 'r' } });
    assert.deepEqual([chip?.label, chip?.tone], ['Blocked · 2', 'danger']);
  });

  it('shows redacted count only, with restore detail in the title', () => {
    const chip = pick({ redacted: 2, restore: { restored: 2, unresolved: 0 }, shadow: { ok: false, stage: 's', reason: 'r' } });
    assert.deepEqual([chip?.label, chip?.tone], ['2 redacted', 'info']);
    assert.ok(chip?.title.includes('Restored: 2'));
  });

  it('shows shadow failed before plain findings, and hides shadow ok', () => {
    const failed = pick({ shadow: { ok: false, stage: 'redact', reason: 'mismatch' } });
    assert.deepEqual([failed?.label, failed?.tone], ['shadow failed · redact/mismatch', 'danger']);
    const ok = pick({ shadow: { ok: true } });
    assert.equal(ok?.label, '2 findings');
    assert.ok(ok?.title.includes('Shadow check: ok'));
  });

  it('uses singular finding', () => {
    assert.equal(pick({ findings: { a: 1 } })?.label, '1 finding');
  });
});
