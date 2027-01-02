import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import { formatUserDateTime } from '../src/lib/datetime.ts';

import {
  autoMapClaimPreview,
  buildHistoryQueryString,
  describeVerdict,
  formatConfidence,
  parseProbeTab,
  probeTabQuery,
  verdictLabel,
  type ProbeRunSnapshot,
  type VerdictLevel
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

  function makeRun(
    level: VerdictLevel,
    confidence: number | null,
    overrides: Partial<ProbeRunSnapshot> = {},
    verdictOverrides: Partial<NonNullable<ProbeRunSnapshot['verdict']>> = {}
  ): ProbeRunSnapshot {
    return {
      id: 'run-1',
      status: 'completed',
      mode: 'provider',
      target: 'anthropic/claude-sonnet-4-5-20250929',
      protocol: 'chat_completions',
      claim: 'claude-sonnet-4.5',
      currentRound: 1,
      samples: [],
      rounds: [],
      verdict: {
        level,
        confident: (confidence ?? 0) >= 0.8,
        detectedModel: 'claude-sonnet-4.5',
        detectedName: 'claude-sonnet-4.5',
        detectedFamily: 'claude',
        confidence,
        reason: 'ok',
        ...verdictOverrides
      },
      referenceVersion: 'v1',
      startedAt: '2027-01-01T00:00:00Z',
      finishedAt: '2027-01-01T00:00:10Z',
      error: null,
      ...overrides
    };
  }

  it('describeVerdict does not blame the provider for a stopped check', () => {
    assert.deepEqual(describeVerdict(makeRun('failed', null, { status: 'cancelled' })), {
      sure: 'No result',
      behavesLike: 'Not checked',
      sentence:
        'This check was stopped before it could judge the model. Check again when you are ready.'
    });
    // A stopped check that already judged something keeps its verdict.
    assert.equal(
      describeVerdict(makeRun('verified', 0.98, { status: 'cancelled' })).sure,
      'Very sure (98%)'
    );
  });

  it('describeVerdict returns behavesLike and sentence for all 8 verdict levels', () => {
    assert.deepEqual(describeVerdict(makeRun('verified', 0.98)), {
      sure: 'Very sure (98%)',
      behavesLike: 'claude-sonnet-4.5',
      sentence: 'This is the model you expected. It behaves like claude-sonnet-4.5. Nothing to do.'
    });

    assert.deepEqual(describeVerdict(makeRun('twin_match', 0.97)), {
      sure: 'Very sure (97%)',
      behavesLike: 'claude-sonnet-4.5',
      sentence:
        'This matches the model you expected. The name you use is an alias or a very close version of claude-sonnet-4.5. Nothing to do.'
    });

    assert.deepEqual(
      describeVerdict(
        makeRun('same_family', 0.96, {}, { detectedModel: 'claude-sonnet-4', detectedName: 'claude-sonnet-4' })
      ),
      {
        sure: 'Very sure (96%)',
        behavesLike: 'claude-sonnet-4',
        sentence:
          'Same family, but not the same model. You expected claude-sonnet-4.5, but it behaves like claude-sonnet-4. Check once more. If it is the same, ask your provider which version they serve.'
      }
    );

    assert.deepEqual(
      describeVerdict(
        makeRun('likely_substituted', 0.96, {}, { detectedModel: 'gpt-4o-mini', detectedName: 'gpt-4o-mini' })
      ),
      {
        sure: 'Very sure (96%)',
        behavesLike: 'gpt-4o-mini',
        sentence:
          'This is not the model you expected. You expected claude-sonnet-4.5, but it behaves like gpt-4o-mini. Check once more. If it is the same, ask your provider.'
      }
    );

    assert.deepEqual(describeVerdict(makeRun('inconsistent', 0.88)), {
      sure: 'Not settled',
      behavesLike: 'Different models',
      sentence:
        'The answers changed between rounds. The provider may be mixing models, or a fallback answered. If you checked a combo, check each provider on its own.'
    });

    assert.deepEqual(describeVerdict(makeRun('inconclusive', 0.62)), {
      sure: 'Not sure (62%)',
      behavesLike: 'Maybe claude-sonnet-4.5',
      sentence:
        'Not enough evidence to decide. The closest guess is claude-sonnet-4.5, but we are not sure enough. Check again later.'
    });

    assert.deepEqual(
      describeVerdict(
        makeRun('unverifiable', null, { claim: '' }, { detectedModel: 'gpt-4o-mini', detectedName: 'gpt-4o-mini' })
      ),
      {
        sure: 'No model to compare with',
        behavesLike: 'Not compared',
        sentence:
          "We can't check this model. The model you expected is not in our list of known models. Choose the model it should be in step 2, then check again."
      }
    );
    assert.equal(describeVerdict(makeRun('unverifiable', 0.71)).sure, 'No model to compare with');

    assert.deepEqual(
      describeVerdict(makeRun('failed', null, {}, { detectedModel: null, detectedName: null })),
      {
        sure: 'No answer to judge',
        behavesLike: 'Unknown',
        sentence:
          'The check did not finish. The provider did not send any usable answer. Test the connection on the Providers page, then check again.'
      }
    );

    assert.deepEqual(describeVerdict(makeRun('failed', null, { verdict: null })), {
      sure: 'No answer to judge',
      behavesLike: 'Unknown',
      sentence:
        'The check did not finish. The provider did not send any usable answer. Test the connection on the Providers page, then check again.'
    });
  });

  it('describeVerdict handles confidence boundaries 0.95 and 0.80', () => {
    assert.equal(describeVerdict(makeRun('verified', 0.95)).sure, 'Very sure (95%)');
    assert.equal(describeVerdict(makeRun('verified', 0.949)).sure, 'Sure (95%)');
    assert.equal(describeVerdict(makeRun('verified', 0.94)).sure, 'Sure (94%)');
    assert.equal(describeVerdict(makeRun('verified', 0.80)).sure, 'Sure (80%)');
    assert.equal(describeVerdict(makeRun('verified', 0.799)).sure, 'Not sure (80%)');
    assert.equal(describeVerdict(makeRun('verified', 0.79)).sure, 'Not sure (79%)');
    assert.equal(describeVerdict(makeRun('verified', null)).sure, 'No answer to judge');
    assert.equal(describeVerdict(makeRun('inconsistent', 0.99)).sure, 'Not settled');
  });

  it('ProbeState supports canRerun, rerun, resetRun, and clears lastRequest on View progress and unmount', async () => {
    const fsSpecifier: string = 'node:fs/promises';
    const fs = (await import(fsSpecifier)) as {
      readFile(url: URL, encoding: string): Promise<string>;
    };
    const state = await fs.readFile(
      new URL('../src/features/probe/state/probe-state.svelte.ts', import.meta.url),
      'utf8'
    );
    assert.ok(state.includes('private lastRequest = $state<StartProbePayload | null>(null);'));
    assert.ok(state.includes('canRerun = $derived.by('));
    assert.ok(state.includes('async rerun(): Promise<void>'));
    assert.ok(state.includes('resetRun(): void'));
    // Unmount and resetRun must clear lastRequest (which may hold custom apiKey)
    const resetBlock = state.slice(state.indexOf('resetRun(): void'), state.indexOf('async watchRun('));
    assert.ok(resetBlock.includes('this.lastRequest = null;'));
    assert.ok(resetBlock.includes('this.activeRun = null;'));
    const mountBlock = state.slice(state.indexOf('mount(): () => void'), state.indexOf('async loadInitial('));
    assert.ok(mountBlock.includes('this.lastRequest = null;'));
    // Opening a run via View progress (watchRun) must clear lastRequest so canRerun is false
    const watchBlock = state.slice(state.indexOf('async watchRun('), state.indexOf('private async watchRunInternal('));
    assert.ok(watchBlock.includes('this.lastRequest = null;'));
    // Error handling in executeProbeRequest keeps existing activeRun untouched and sets errorMsg
    const execBlock = state.slice(
      state.indexOf('private async executeProbeRequest('),
      state.indexOf('resetRun(): void')
    );
    assert.ok(execBlock.includes('this.errorMsg = formatApiError(res);'));
    assert.ok(!execBlock.includes('this.activeRun = null'));
  });

  it('ProbeState uses runGeneration to ignore stale polls/requests after resetRun and keeps polling cancelled runs until verdict arrives', async () => {
    const fsSpecifier: string = 'node:fs/promises';
    const fs = (await import(fsSpecifier)) as {
      readFile(url: URL, encoding: string): Promise<string>;
    };
    const state = await fs.readFile(
      new URL('../src/features/probe/state/probe-state.svelte.ts', import.meta.url),
      'utf8'
    );
    assert.ok(state.includes('private runGeneration = 0;'));
    const resetBlock = state.slice(state.indexOf('resetRun(): void'), state.indexOf('async watchRun('));
    assert.ok(resetBlock.includes('this.runGeneration += 1;'));
    assert.ok(state.includes('if (this.destroyed || gen !== this.runGeneration) return false;'));
    assert.ok(state.includes('if (this.destroyed || gen !== this.runGeneration) return;'));
    assert.ok(state.includes("run.status === 'cancelled' && run.verdict === null"));
  });
});
