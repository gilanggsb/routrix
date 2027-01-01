import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { formatUserDateTime } from '../src/lib/datetime.ts';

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
  it('formats the History table and details timestamps explicitly in UTC', async () => {
    const fsSpecifier: string = 'node:fs/promises';
    const fs = (await import(fsSpecifier)) as {
      readFile(url: URL, encoding: string): Promise<string>;
    };
    const panel = await fs.readFile(
      new URL('../src/features/probe/ui/ProbeHistoryPanel.svelte', import.meta.url),
      'utf8'
    );
    assert.ok(panel.includes('utcTimestamp(item.createdAt)'));
    assert.ok(panel.includes("formatUserDateTime(run.createdAt, '—', 'UTC')"));
    assert.equal(
      formatUserDateTime('2026-12-31T23:15:00.000Z', '—', 'UTC', 'en-US'),
      'Thursday, 31 Dec 2026, 23:15:00 UTC'
    );
  });
  it('History ignores stale list requests and invalidates requests when clearing', async () => {
    const fsSpecifier: string = 'node:fs/promises';
    const fs = (await import(fsSpecifier)) as {
      readFile(url: URL, encoding: string): Promise<string>;
    };
    const state = await fs.readFile(
      new URL('../src/features/probe/state/probe-state.svelte.ts', import.meta.url),
      'utf8'
    );
    const loadHistory = state.slice(state.indexOf('async loadHistory('), state.indexOf('async confirmClearHistory('));
    const clearHistory = state.slice(state.indexOf('async confirmClearHistory('));
    assert.ok(loadHistory.includes('const requestId = ++this.historyRequestId'));
    assert.ok(loadHistory.indexOf('if (requestId !== this.historyRequestId) return;') > loadHistory.indexOf('await fetchProbeHistory'));
    assert.ok(loadHistory.includes('this.historyPage = null;'));
    assert.ok(clearHistory.indexOf('++this.historyRequestId') < clearHistory.indexOf('await clearProbeHistory()'));
    assert.ok(clearHistory.includes('++this.historyRequestId;\n      await this.loadHistory(true)'));
    assert.ok(clearHistory.includes('clearId === this.historyClearId'));
    assert.ok(clearHistory.includes('Unable to clear probe history. Please try again.'));
    assert.ok(loadHistory.includes('Unable to load probe history. Please try again.'));
    assert.ok(loadHistory.includes('if (requestId === this.historyRequestId) this.historyLoading = false;'));
  });

  it('Copy Ref invalidates on drawer boundaries and guards overlapping attempts', async () => {
    const fsSpecifier: string = 'node:fs/promises';
    const fs = (await import(fsSpecifier)) as {
      readFile(url: URL, encoding: string): Promise<string>;
    };
    const panel = await fs.readFile(
      new URL('../src/features/probe/ui/ProbeHistoryPanel.svelte', import.meta.url),
      'utf8'
    );
    assert.ok(panel.includes('copyAttempt += 1;'));
    assert.ok(panel.includes('function beginCopySession(run: NonNullable<typeof probe.selectedHistoryRun> | null)'));
    assert.ok(panel.includes('const attempt = ++copyAttempt;'));
    assert.equal((panel.match(/session !== copySession \|\| attempt !== copyAttempt/g) ?? []).length, 3);
    assert.ok(panel.includes('onclick={() => beginCopySession(item)}'));
    assert.ok(panel.includes('onclose={() => beginCopySession(null)}'));
    assert.ok(panel.includes('onclick={() => beginCopySession(null)}'));
  });

  it('History uses all verdict tone variants and adapts its filters', async () => {
    const fsSpecifier: string = 'node:fs/promises';
    const fs = (await import(fsSpecifier)) as {
      readFile(url: URL, encoding: string): Promise<string>;
    };
    const panel = await fs.readFile(
      new URL('../src/features/probe/ui/ProbeHistoryPanel.svelte', import.meta.url),
      'utf8'
    );
    const css = await fs.readFile(
      new URL('../src/features/probe/ui/ProbePage.css', import.meta.url),
      'utf8'
    );
    assert.ok(panel.includes("if (tone === 'ok') return Check"));
    assert.ok(panel.includes("if (tone === 'warn') return AlertTriangle"));
    assert.ok(panel.includes("if (tone === 'danger') return X"));
    assert.ok(panel.includes('<th>Time (UTC)</th><th>Mode &amp; Target</th><th>Verdict</th><th>Top Match with confidence</th><th>Details</th>'));
    const table = panel.slice(panel.indexOf('<table class="probe-table">'), panel.indexOf('</table>'));
    assert.equal((table.match(/<th>/g) ?? []).length, 5);
    assert.ok(!table.includes('<th>Protocol</th>'));
    assert.ok(!table.includes('<th>Claimed</th>'));
    assert.ok(!table.includes('<th>Samples</th>'));
    assert.ok(!table.includes('<th>Ref</th>'));
    assert.ok(panel.includes("run.referenceVersion.length > 8 ? `${run.referenceVersion.slice(0, 8)}…` : run.referenceVersion"));
    assert.ok(panel.includes('navigator.clipboard.writeText(value)'));
    assert.ok(panel.includes('if (session !== copySession || attempt !== copyAttempt) return;'));
    assert.ok(panel.includes('copySession += 1;'));
    assert.ok(panel.includes("copyFeedback = 'Copy unavailable'"));
    assert.ok(panel.includes("copyFeedback = 'Could not copy reference version'"));
    assert.ok(panel.includes('<span class="probe-history-copy-feedback" role="status" aria-live="polite">{copyFeedback}</span>'));
    assert.ok(panel.includes('<SuccessToast message={copySuccess} durationMs={1500} ondismiss={() => (copySuccess = \'\')} />'));
    assert.ok(css.includes('.probe-history-copy-feedback.visible'));
    assert.ok(css.includes('clip-path: inset(50%);'));
    assert.ok(css.includes('clip-path: none;'));
    assert.ok(!css.includes('display: none;'));
    assert.ok(panel.includes('onclick={() => void copyReference(run.id, run.referenceVersion)}'));
    assert.ok(panel.includes('iconOnly size="sm"'));
    assert.ok(panel.includes('{run.validSamples} valid'));
    assert.ok(panel.includes('{#if run.referenceVersion}'));
    assert.ok(css.includes('max-width: min(36ch, 100%);'));
    assert.ok(!css.includes('min-width: 66rem;'));
    assert.ok(css.includes('color: var(--rx-text-muted);'));
    assert.ok(css.includes('.probe-history-copy-feedback'));
    assert.ok(panel.includes('return CircleHelp'));
    for (const tone of ['ok', 'warn', 'danger', 'muted']) {
      assert.ok(css.includes(`.probe-history-verdict.${tone}`));
    }
    assert.ok(css.includes('@media (min-width: 861px) and (max-width: 1120px)'));
    assert.ok(panel.includes('No probe runs match these filters.'));
    assert.ok(panel.includes('History could not be loaded.'));
    assert.ok(panel.includes('filters.search.trim()'));
    assert.ok(panel.includes("filters.search.trim() ||"));
    assert.ok(panel.includes("filters.mode !== 'all'"));
  });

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
