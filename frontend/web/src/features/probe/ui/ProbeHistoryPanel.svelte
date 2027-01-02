<script lang="ts">
  import { AlertTriangle, Check, ChevronDown, CircleHelp, Copy, Search, X } from '@lucide/svelte';
  import { onDestroy, untrack } from 'svelte';
  import { formatUserDateTime } from '../../../lib/datetime';
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import SuccessToast from '../../dashboard/ui/SuccessToast.svelte';
  import {
    formatConfidence,
    modeLabel,
    protocolLabel,
    verdictLabel,
    verdictTone
  } from '../logic/probe-pure';
  import type { ProbeState } from '../state/probe-state.svelte';

  interface Props {
    state: ProbeState;
  }

  let { state: probe }: Props = $props();
  let draft = $state(untrack(() => ({ ...probe.historyFilters })));
  let searchTimer: ReturnType<typeof setTimeout> | null = null;
  let copiedReferenceId = $state<string | null>(null);
  let copyFeedback = $state('');
  let copySuccess = $state('');
  let copyFeedbackTimer: ReturnType<typeof setTimeout> | null = null;
  let copySession = 0;
  let copyAttempt = 0;

  function beginCopySession(run: NonNullable<typeof probe.selectedHistoryRun> | null) {
    copySession += 1;
    copyAttempt += 1;
    copiedReferenceId = null;
    copyFeedback = '';
    copySuccess = '';
    if (copyFeedbackTimer !== null) {
      clearTimeout(copyFeedbackTimer);
      copyFeedbackTimer = null;
    }
    probe.selectedHistoryRun = run;
  }

  async function copyReference(id: string, value: string) {
    const session = copySession;
    const attempt = ++copyAttempt;
    if (typeof navigator === 'undefined' || !navigator.clipboard?.writeText) {
      if (session !== copySession || attempt !== copyAttempt) return;
      copyFeedback = 'Copy unavailable';
    } else {
      try {
        await navigator.clipboard.writeText(value);
        if (session !== copySession || attempt !== copyAttempt) return;
        copiedReferenceId = id;
        copySuccess = 'Reference version copied';
        copyFeedback = '';
      } catch {
        if (session !== copySession || attempt !== copyAttempt) return;
        copiedReferenceId = null;
        copyFeedback = 'Could not copy reference version';
      }
    }
    if (copyFeedbackTimer !== null) clearTimeout(copyFeedbackTimer);
    copyFeedbackTimer = setTimeout(() => {
      copiedReferenceId = null;
      copyFeedback = '';
      copyFeedbackTimer = null;
    }, 1500);
  }

  function cancelSearchTimer() {
    if (searchTimer !== null) {
      clearTimeout(searchTimer);
      searchTimer = null;
    }
  }

  function applyFilters() {
    cancelSearchTimer();
    probe.historyFilters = { ...draft };
    void probe.loadHistory(true);
  }

  function scheduleSearch() {
    cancelSearchTimer();
    searchTimer = setTimeout(() => {
      searchTimer = null;
      probe.historyFilters = { ...draft };
      void probe.loadHistory(true);
    }, 350);
  }

  function onSearchSubmit(event: SubmitEvent) {
    event.preventDefault();
    applyFilters();
  }

  function utcTimestamp(value: string): string {
    const date = new Date(value);
    if (Number.isNaN(date.getTime())) return '—';
    return `${date.getUTCFullYear()}-${String(date.getUTCMonth() + 1).padStart(2, '0')}-${String(date.getUTCDate()).padStart(2, '0')} ${String(date.getUTCHours()).padStart(2, '0')}:${String(date.getUTCMinutes()).padStart(2, '0')}`;
  }

  function hasActiveFilters() {
    const filters = probe.historyFilters;
    return Boolean(
      filters.search.trim() ||
      (filters.mode && filters.mode !== 'all') ||
      (filters.protocol && filters.protocol !== 'all') ||
      (filters.verdict && filters.verdict !== 'all') ||
      (filters.timeRange && filters.timeRange !== 'all')
    );
  }

  function metadata() {
    const page = probe.historyPage;
    if (!page) return probe.historyLoading ? 'Loading runs…' : 'History unavailable';
    if (page.total === 0) return hasActiveFilters() ? '0 matching runs' : '0 runs';
    const start = (page.page - 1) * 10 + 1;
    const end = Math.min(page.page * 10, page.total);
    return `${start}–${end} of ${page.total} runs${hasActiveFilters() ? ' · filtered' : ''}`;
  }

  function historyIcon(tone: string) {
    if (tone === 'ok') return Check;
    if (tone === 'warn') return AlertTriangle;
    if (tone === 'danger') return X;
    return CircleHelp;
  }

  onDestroy(() => {
    copySession += 1;
    cancelSearchTimer();
    if (copyFeedbackTimer !== null) clearTimeout(copyFeedbackTimer);
  });
</script>

<section class="probe-history" aria-label="Probe history">
  <div class="probe-history-filters">
    <form class="probe-history-search-form" role="search" onsubmit={onSearchSubmit}>
      <label class="probe-history-search">
        <span class="sr-only">Search probe history</span>
        <input
          id="probe-history-search"
          bind:value={draft.search}
          oninput={scheduleSearch}
          placeholder="Search target, claimed, top match, …"
          aria-label="Search probe history"
        />
        <Search size={16} aria-hidden="true" />
      </label>
    </form>
    <label class="probe-history-select">
      <span class="sr-only">Filter by mode</span>
      <select aria-label="Filter by mode" bind:value={draft.mode} onchange={applyFilters}>
        <option value="">All modes</option><option value="provider">Provider</option><option value="model">Model / Combo</option><option value="custom">Custom endpoint</option>
      </select><ChevronDown size={15} aria-hidden="true" />
    </label>
    <label class="probe-history-select">
      <span class="sr-only">Filter by protocol</span>
      <select aria-label="Filter by protocol" bind:value={draft.protocol} onchange={applyFilters}>
        <option value="">All protocols</option><option value="chat_completions">Chat Completions</option><option value="responses">Responses</option><option value="messages">Messages</option>
      </select><ChevronDown size={15} aria-hidden="true" />
    </label>
    <label class="probe-history-select">
      <span class="sr-only">Filter by verdict</span>
      <select aria-label="Filter by verdict" bind:value={draft.verdict} onchange={applyFilters}>
        <option value="">All verdicts</option><option value="verified">Verified</option><option value="twin_match">Twin Match</option><option value="same_family">Same Family</option><option value="likely_substituted">Likely Substituted</option><option value="inconsistent">Inconsistent</option><option value="inconclusive">Inconclusive</option><option value="unverifiable">Unverifiable</option><option value="failed">Failed</option>
      </select><ChevronDown size={15} aria-hidden="true" />
    </label>
    <label class="probe-history-select">
      <span class="sr-only">Filter by UTC time range</span>
      <select aria-label="Filter by UTC time range" bind:value={draft.timeRange} onchange={applyFilters}>
        <option value="all">Any time (UTC)</option><option value="24h">Last 24h (UTC)</option><option value="7d">Last 7d (UTC)</option><option value="30d">Last 30d (UTC)</option>
      </select><ChevronDown size={15} aria-hidden="true" />
    </label>
  </div>

  <div class="probe-history-meta">
    <span class="rx-muted">{metadata()}</span>
    <Button variant="danger" size="sm" disabled={!probe.historyPage || probe.historyPage.total === 0} onclick={() => (probe.clearModalOpen = true)}>Clear History</Button>
  </div>

  {#if probe.historyError}<StatusBanner errorMsg={probe.historyError} />{/if}
  {#if probe.historyLoading}
    <p class="rx-muted" role="status">Loading probe history…</p>
  {:else if probe.historyError}
    <p class="rx-muted probe-history-empty">History could not be loaded.</p>
  {:else if !probe.historyPage || probe.historyPage.items.length === 0}
    <p class="rx-muted probe-history-empty">{hasActiveFilters() ? 'No probe runs match these filters.' : 'No probe runs recorded yet.'}</p>
  {:else}
    <div class="probe-table-wrap">
      <table class="probe-table">
        <thead><tr><th>Time (UTC)</th><th>Mode &amp; Target</th><th>Verdict</th><th>Top Match with confidence</th><th>Details</th></tr></thead>
        <tbody>
          {#each probe.historyPage.items as item (item.id)}
            {@const tone = verdictTone(item.verdict)}
            {@const VerdictIcon = historyIcon(tone)}
            <tr>
              <td class="probe-history-time">{utcTimestamp(item.createdAt)}</td>
              <td><div class="probe-history-mode">{modeLabel(item.mode)}</div><code class="probe-history-target">{item.target}</code></td>
              <td><span class={`probe-history-verdict ${tone}`}><VerdictIcon size={14} aria-hidden="true" />{verdictLabel(item.verdict)}</span></td>
              <td><code>{item.topModel ?? '—'}</code><span class="probe-history-confidence">{formatConfidence(item.confidence)}</span></td>
              <td><Button variant="secondary" size="sm" onclick={() => beginCopySession(item)}>Details</Button></td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
    <div class="probe-pagination">
      <span class="rx-muted">Page {probe.historyPage.page} of {probe.historyPage.totalPages}</span>
      <div class="probe-history-page-actions">
        <Button variant="secondary" size="sm" disabled={probe.historyPage.page <= 1} onclick={() => { probe.historyPageNum = Math.max(1, probe.historyPageNum - 1); void probe.loadHistory(false); }}>Previous</Button>
        <Button variant="secondary" size="sm" disabled={probe.historyPage.page >= probe.historyPage.totalPages} onclick={() => { probe.historyPageNum += 1; void probe.loadHistory(false); }}>Next</Button>
      </div>
    </div>
  {/if}
</section>

<ModalDialog open={probe.selectedHistoryRun !== null} title="Probe Details" placement="drawer" onclose={() => beginCopySession(null)}>
  {#if copySuccess}<div class="probe-history-success-toast"><SuccessToast message={copySuccess} durationMs={1500} ondismiss={() => (copySuccess = '')} /></div>{/if}
  {#if copyFeedback}<span class="probe-history-copy-feedback" role="status" aria-live="polite">{copyFeedback}</span>{/if}
  {#if probe.selectedHistoryRun}
    {@const run = probe.selectedHistoryRun}
    {@const tone = verdictTone(run.verdict)}
    {@const VerdictIcon = historyIcon(tone)}
    <div class="probe-history-drawer">
      <div class="probe-history-drawer-run"><code>{run.id}</code><span>{formatUserDateTime(run.createdAt, '—', 'UTC')}</span></div>
      <div class="probe-history-summary">
        <div class={`probe-history-summary-verdict ${tone}`}><VerdictIcon size={16} aria-hidden="true" /><strong>{verdictLabel(run.verdict)}</strong></div>
        <dl>
          <div><dt>Mode</dt><dd>{modeLabel(run.mode)}</dd></div>
          <div><dt>Target</dt><dd><code>{run.target}</code></dd></div>
          <div><dt>Protocol</dt><dd>{protocolLabel(run.protocol)}</dd></div>
          <div><dt>Claimed</dt><dd><code>{run.claim}</code></dd></div>
          <div><dt>Top Match with confidence</dt><dd><code>{run.topModel ?? '—'}</code><span>{formatConfidence(run.confidence)}</span></dd></div>
          <div><dt>Samples</dt><dd>{run.validSamples} valid</dd></div>
          {#if run.referenceVersion}<div class="probe-history-detail-reference"><dt>Reference</dt><dd><code class="probe-history-ref-value" title={run.referenceVersion}>{run.referenceVersion.length > 8 ? `${run.referenceVersion.slice(0, 8)}…` : run.referenceVersion}</code><Button unstyled class="probe-history-ref-copy" iconOnly size="sm" icon={copiedReferenceId === run.id ? Check : Copy} label={copiedReferenceId === run.id ? 'Copied!' : 'Copy full reference version'} onclick={() => void copyReference(run.id, run.referenceVersion)} /></dd></div>{/if}
        </dl>
      </div>
      {#if run.roundsDetail && run.roundsDetail.length > 0}
        {@const scoredRounds = run.roundsDetail.map((round) => ({
          round,
          scoredCandidates: round.top3.filter((candidate) => candidate.probability !== null && Number.isFinite(candidate.probability))
        }))}
        {@const roundsWithScores = scoredRounds.filter(({ scoredCandidates }) => scoredCandidates.length > 0)}
        {#if roundsWithScores.length > 0}
          <div class="probe-history-rounds">
            <h3>Rounds</h3>
            {#each roundsWithScores as { round, scoredCandidates }}
              <section class="probe-history-round-card" aria-label={`Round ${round.round}`}>
                <div class="probe-history-round-heading"><strong>Round {round.round}</strong><span>{round.validSamples} valid</span></div>
                <ol>{#each scoredCandidates as candidate}<li><code>{candidate.model}</code><span class="probe-history-score">{formatConfidence(candidate.probability!)}<span class="probe-history-score-track"><span style={`width: ${Math.max(0, Math.min(100, candidate.probability! * 100))}%`}></span></span></span></li>{/each}</ol>
              </section>
            {/each}
          </div>
        {/if}
        {#if scoredRounds.length > roundsWithScores.length}<p class="probe-history-rounds-note">{scoredRounds.length - roundsWithScores.length} {scoredRounds.length - roundsWithScores.length === 1 ? 'round has' : 'rounds have'} no available scores.</p>{/if}
      {/if}
      <footer class="probe-history-drawer-footer"><Button variant="secondary" onclick={() => beginCopySession(null)}>Close</Button></footer>
    </div>
  {/if}
</ModalDialog>

<ModalDialog open={probe.clearModalOpen} title="Clear Probe History" closeDisabled={probe.clearingHistory} onclose={() => (probe.clearModalOpen = false)}>
  <p>Are you sure you want to delete all recorded probe runs? This cannot be undone.</p>
  <div class="probe-history-clear-actions"><Button variant="secondary" disabled={probe.clearingHistory} onclick={() => (probe.clearModalOpen = false)}>Cancel</Button><Button variant="danger" loading={probe.clearingHistory} loadingLabel="Clearing…" onclick={() => void probe.confirmClearHistory()}>Clear History</Button></div>
</ModalDialog>
