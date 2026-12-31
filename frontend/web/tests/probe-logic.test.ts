import assert from 'node:assert/strict';
import { describe, it } from 'node:test';

import {
  autoMapClaimPreview,
  buildHistoryQueryString,
  formatConfidence,
  parseProbeTab,
  probeTabQuery,
  verdictLabel
} from '../src/features/probe/logic/probe-pure.ts';
import {
  buildProbeModelPatch,
  DEFAULT_PROBE_MODEL_VALUES,
  extractProbeModelValues
} from '../src/features/settings/logic/settings-pure.ts';

describe('probe-pure and probe settings', () => {
  it('parseProbeTab and probeTabQuery round-trip', () => {
    assert.equal(parseProbeTab(''), 'run');
    assert.equal(parseProbeTab('?tab=history'), 'history');
    assert.equal(probeTabQuery('run'), '');
    assert.equal(probeTabQuery('history'), '?tab=history');
  });

  it('autoMapClaimPreview strips provider prefix and date tags', () => {
    const lib = [
      { id: 'gpt-4o', displayName: 'GPT-4o', family: 'gpt-4', familyName: 'GPT-4' },
      {
        id: 'claude-3-5-sonnet',
        displayName: 'Claude 3.5 Sonnet',
        family: 'claude-3.5',
        familyName: 'Claude 3.5'
      }
    ];
    assert.equal(autoMapClaimPreview('openai/gpt-4o-2024-08-06', lib)?.id, 'gpt-4o');
    assert.equal(autoMapClaimPreview('anthropic/claude-3-5-sonnet-20241022', lib)?.id, 'claude-3-5-sonnet');
    assert.equal(autoMapClaimPreview('unknown-model', lib), null);
  });

  it('buildHistoryQueryString enforces 10 per page and UTC filters', () => {
    const qs = buildHistoryQueryString(
      {
        search: 'gpt',
        mode: 'custom',
        protocol: 'responses',
        verdict: 'verified',
        timeRange: '24h'
      },
      2,
      Date.UTC(2026, 11, 31, 12, 0, 0)
    );
    const params = new URLSearchParams(qs);
    assert.equal(params.get('page'), '2');
    assert.equal(params.get('pageSize'), '10');
    assert.equal(params.get('search'), 'gpt');
    assert.equal(params.get('mode'), 'custom');
    assert.equal(params.get('protocol'), 'responses');
    assert.equal(params.get('verdict'), 'verified');
    assert.equal(params.get('from'), '2026-12-30T12:00:00Z');
  });

  it('verdictLabel and formatConfidence format cleanly', () => {
    assert.equal(verdictLabel('likely_substituted'), 'Likely Substituted');
    assert.equal(formatConfidence(0.954), '95.4%');
    assert.equal(formatConfidence(null), '—');
  });

  it('extractProbeModelValues and buildProbeModelPatch preserve defaults and trim', () => {
    assert.deepEqual(extractProbeModelValues({}), DEFAULT_PROBE_MODEL_VALUES);
    const patch = buildProbeModelPatch({
      enabled: false,
      dailyCheck: true,
      source: 'custom',
      customSourceUrl: ' https://mirror.example.com/data/ ',
      localDir: ''
    });
    assert.deepEqual(patch, {
      probeModel: {
        enabled: false,
        dailyCheck: true,
        source: 'custom',
        customSourceUrl: 'https://mirror.example.com/data/',
        localDir: ''
      }
    });
  });
});
