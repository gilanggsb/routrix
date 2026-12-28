import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  buildNerConfirmDetails,
  downloadProgress,
  formatNerBytes,
  isNerPollingState,
  nerDownloadLabel,
  NER_DEFAULT_LICENSE,
  NER_DEFAULT_MODEL,
  formatIdleMinutes,
  nerExpectedRam,
  NER_FALLBACK_DISK_LABEL,
  NER_FALLBACK_DOWNLOAD_LABEL,
  NER_MODEL_MISSING_STATUS,
  NER_PROFILE_NOTE,
  NER_SCAN_SPEED,
  nerFailureMessage,
  nerStatusBadge,
  parseNerStatus
} from '../src/features/privacy/logic/ner-format.ts';
import {
  formatThresholdInput,
  parseThreshold,
  shouldResetThresholdDrafts,
  thresholdsChanged,
  validateNerThresholds
} from '../src/features/privacy/logic/ner-thresholds.ts';
import {
  buildPrivacyFirewallPatch,
  defaultPrivacyFirewall,
  extractPrivacyFirewallConfig
} from '../src/features/settings/logic/privacy-pure.ts';

describe('ner byte formatting and progress', () => {
  it('formats byte counts cleanly across B, KB, MB and GB', () => {
    assert.equal(formatNerBytes(0), '0 B');
    assert.equal(formatNerBytes(-5), '0 B');
    assert.equal(formatNerBytes(512), '512 B');
    assert.equal(formatNerBytes(2048), '2.0 KB');
    assert.equal(formatNerBytes(213_284_648), '203.4 MB');
    assert.equal(formatNerBytes(2 * 1024 * 1024 * 1024), '2.00 GB');
  });

  it('computes clamped download progress and byte labels', () => {
    const half = downloadProgress(100 * 1024 * 1024, 200 * 1024 * 1024);
    assert.equal(half.percent, 50);
    assert.equal(half.label, '100.0 MB / 200.0 MB (50%)');

    const over = downloadProgress(250 * 1024 * 1024, 200 * 1024 * 1024);
    assert.equal(over.percent, 100);

    const unknownTotal = downloadProgress(5 * 1024 * 1024, 0);
    assert.equal(unknownTotal.percent, 0);
    assert.equal(unknownTotal.label, '5.0 MB downloaded');
  });
});

describe('ner confirm dialog details and status helpers', () => {
  it('uses API size, model and license when provided', () => {
    const details = buildNerConfirmDetails({
      state: 'not_installed',
      model: 'knowledgator/gliner-pii-base-v1.0 (int8)',
      license: 'Apache-2.0',
      installedVersion: null,
      version: '1',
      downloadBytes: 213_284_648
    }, 15);
    assert.equal(details.isUpdate, false);
    assert.equal(details.title, 'Enable name and address detection');
    assert.equal(details.confirmLabel, 'Download and enable');
    assert.equal(details.model, 'knowledgator/gliner-pii-base-v1.0 (int8)');
    assert.equal(details.downloadSize, '203.4 MB');
    assert.equal(details.diskUse, '~223.4 MB');
    assert.equal(details.expectedRam, nerExpectedRam(15));
    assert.ok(/0\.5 GB while loaded/.test(details.expectedRam));
    assert.ok(/0\.8 GB under load/.test(details.expectedRam));
    assert.ok(/15 minutes idle/.test(details.expectedRam));
    assert.equal(details.scanSpeed, NER_SCAN_SPEED);
    assert.equal(details.profileNote, NER_PROFILE_NOTE);
    assert.ok(/log only/.test(details.profileNote));
    assert.equal(details.license, 'Apache-2.0');
    assert.ok(/stays on this server/i.test(details.privacyNote));
  });

  it('shows a short status when detection is on without a model', () => {
    assert.ok(/Model not installed/.test(NER_MODEL_MISSING_STATUS));
    assert.ok(/address cues/.test(NER_MODEL_MISSING_STATUS));
  });

  it('falls back to T1 estimates when downloadBytes is absent and switches copy for updates', () => {
    const fallback = buildNerConfirmDetails(null, 5);
    assert.equal(fallback.model, NER_DEFAULT_MODEL);
    assert.equal(fallback.license, NER_DEFAULT_LICENSE);
    assert.equal(fallback.downloadSize, NER_FALLBACK_DOWNLOAD_LABEL);
    assert.equal(fallback.diskUse, NER_FALLBACK_DISK_LABEL);

    const update = buildNerConfirmDetails({
      state: 'update_available',
      model: NER_DEFAULT_MODEL,
      license: NER_DEFAULT_LICENSE,
      installedVersion: '1',
      version: '2',
      downloadBytes: 220 * 1024 * 1024
    }, 5);
    assert.equal(update.isUpdate, true);
    assert.equal(update.title, 'Update name and address model');
    assert.equal(update.confirmLabel, 'Download update');
    assert.equal(update.downloadSize, '220.0 MB');
  });

  it('maps every model state to a badge and polling flag', () => {
    assert.deepEqual(nerStatusBadge('not_installed'), { label: 'Not installed', tone: 'neutral' });
    assert.deepEqual(nerStatusBadge('downloading'), { label: 'Downloading', tone: 'info' });
    assert.deepEqual(nerStatusBadge('verifying'), { label: 'Verifying', tone: 'info' });
    assert.deepEqual(nerStatusBadge('ready'), { label: 'Ready', tone: 'ok' });
    assert.deepEqual(nerStatusBadge('update_available'), { label: 'Update available', tone: 'warn' });
    assert.deepEqual(nerStatusBadge('failed'), { label: 'Failed', tone: 'danger' });
    assert.deepEqual(nerStatusBadge('unavailable'), { label: 'Unavailable', tone: 'neutral' });

    assert.equal(isNerPollingState('downloading'), true);
    assert.equal(isNerPollingState('verifying'), true);
    assert.equal(isNerPollingState('ready'), false);
    assert.equal(isNerPollingState('not_installed'), false);
    assert.equal(isNerPollingState(null), false);
  });

  it('returns plain-word failure reasons and parses server payloads defensively', () => {
    assert.equal(
      nerFailureMessage('The file did not match its checksum. It was removed.'),
      'The file did not match its checksum. It was removed.'
    );
    assert.ok(/failed/i.test(nerFailureMessage('')));
    assert.ok(/failed/i.test(nerFailureMessage(undefined)));

    assert.equal(parseNerStatus(null), null);
    assert.equal(parseNerStatus({ state: 'unknown' }), null);
    const parsed = parseNerStatus({
      state: 'downloading',
      model: 'custom/model',
      license: 'Apache-2.0',
      installedVersion: null,
      bytes: 1000,
      total: 2000,
      downloadBytes: 2000
    });
    assert.equal(parsed?.state, 'downloading');
    assert.equal(parsed?.bytes, 1000);
    assert.equal(parsed?.total, 2000);
    assert.equal(parsed?.downloadBytes, 2000);
  });
});

describe('ner threshold validation and policy round-trip', () => {
  it('validates per-label thresholds within [0.10, 0.95]', () => {
    assert.deepEqual(parseThreshold('0.5'), { ok: true, value: 0.5 });
    assert.deepEqual(parseThreshold('0.1'), { ok: true, value: 0.1 });
    assert.deepEqual(parseThreshold('0.95'), { ok: true, value: 0.95 });
    assert.deepEqual(parseThreshold(' 0.15 '), { ok: true, value: 0.15 });

    for (const bad of ['', '   ', 'abc', '0.01', '0.05', '0.96', '1', '2', '-0.5']) {
      const result = parseThreshold(bad);
      assert.equal(result.ok, false, `expected ${bad} to be rejected`);
    }

    const ok = validateNerThresholds('0.45', '0.2');
    assert.equal(ok.valid, true);
    if (ok.valid) {
      assert.deepEqual(ok.value, { person: 0.45, address: 0.2 });
    }

    const badBoth = validateNerThresholds('0.01', '1.5');
    assert.equal(badBoth.valid, false);
    assert.ok(badBoth.errors.person.length > 0);
    assert.ok(badBoth.errors.address.length > 0);
  });

  it('tracks threshold edits and formats inputs', () => {
    assert.equal(formatThresholdInput(0.5), '0.5');
    assert.equal(formatThresholdInput(0.30000001), '0.3');
    assert.equal(thresholdsChanged({ person: 0.5, address: 0.3 }, '0.5', '0.3'), false);
    assert.equal(thresholdsChanged({ person: 0.5, address: 0.3 }, '0.50', '0.30'), false);
    assert.equal(thresholdsChanged({ person: 0.5, address: 0.3 }, '0.45', '0.3'), true);
    assert.equal(thresholdsChanged({ person: 0.5, address: 0.3 }, 'bad', '0.3'), true);
  });

  it('extracts and patches privacyFirewall.ner with defaults when absent', () => {
    const def = defaultPrivacyFirewall();
    assert.deepEqual(def.ner, { enabled: false, thresholds: { person: 0.5, address: 0.3 }, idleUnloadMinutes: 5, concurrency: 2 });

    const extracted = extractPrivacyFirewallConfig({
      privacyFirewall: {
        mode: 'redact',
        ner: { enabled: true, thresholds: { person: 0.45, address: 0.2 } }
      }
    });
    assert.deepEqual(extracted.ner, {
      enabled: true,
      thresholds: { person: 0.45, address: 0.2 },
      idleUnloadMinutes: 5,
      concurrency: 2
    });

    const patch = buildPrivacyFirewallPatch(extracted).privacyFirewall;
    assert.deepEqual(patch.ner, {
      enabled: true,
      thresholds: { person: 0.45, address: 0.2 },
      idleUnloadMinutes: 5,
      concurrency: 2
    });
  });

  it('keeps valid idleUnloadMinutes and falls back to 5 when missing or unknown', () => {
    const read = (ner: Record<string, unknown>) =>
      extractPrivacyFirewallConfig({ privacyFirewall: { mode: 'redact', ner } }).ner?.idleUnloadMinutes;
    assert.equal(read({ enabled: true, idleUnloadMinutes: 1 }), 1);
    assert.equal(read({ enabled: true, idleUnloadMinutes: 60 }), 60);
    assert.equal(read({ enabled: true }), 5);
    assert.equal(read({ enabled: true, idleUnloadMinutes: 7 }), 5);
    assert.equal(read({ enabled: true, idleUnloadMinutes: null }), 5);
  });

  it('keeps concurrency 1 or 2 and falls back to 2 otherwise', () => {
    const read = (ner: Record<string, unknown>) =>
      extractPrivacyFirewallConfig({ privacyFirewall: { mode: 'redact', ner } }).ner?.concurrency;
    assert.equal(read({ enabled: true, concurrency: 1 }), 1);
    assert.equal(read({ enabled: true, concurrency: 2 }), 2);
    assert.equal(read({ enabled: true }), 2);
    assert.equal(read({ enabled: true, concurrency: 3 }), 2);
    assert.equal(read({ enabled: true, concurrency: 0 }), 2);
    assert.equal(read({ enabled: true, concurrency: '1' }), 2);
  });

  it('formats idle minutes with a singular unit for one', () => {
    assert.equal(formatIdleMinutes(1), '1 minute');
    assert.equal(formatIdleMinutes(15), '15 minutes');
    assert.ok(/Freed after 1 minute idle\./.test(nerExpectedRam(1)));
  });
});

describe('ner download label', () => {
  it('shows a start label before the status reports a download', () => {
    assert.equal(nerDownloadLabel(null), 'Starting download…');
  });

  it('shows percent while downloading and a verify label after', () => {
    const base = { model: '', license: '', version: '' } as never;
    const downloading = { ...(base as object), state: 'downloading', bytes: 50, total: 200 } as never;
    const verifying = { ...(base as object), state: 'verifying' } as never;
    assert.equal(nerDownloadLabel(downloading), 'Downloading… 25%');
    assert.equal(nerDownloadLabel(verifying), 'Verifying…');
  });
});

describe('ner threshold draft reset rule', () => {
  const a = { person: 0.5, address: 0.3 };
  it('resets on first sight', () => {
    assert.equal(shouldResetThresholdDrafts(null, a, false), true);
  });
  it('does not reset when the saved numbers are unchanged', () => {
    assert.equal(shouldResetThresholdDrafts(a, { ...a }, false), false);
    assert.equal(shouldResetThresholdDrafts(a, { ...a }, true), false);
  });
  it('resets on a changed saved value only when not dirty', () => {
    const b = { person: 0.6, address: 0.3 };
    assert.equal(shouldResetThresholdDrafts(a, b, false), true);
    assert.equal(shouldResetThresholdDrafts(a, b, true), false);
  });
});
