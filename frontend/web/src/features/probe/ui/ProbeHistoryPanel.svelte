<script lang="ts">
  import { Trash2 } from '@lucide/svelte';
  import { formatUserDateTime } from '../../../lib/datetime';
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import SearchInput from '../../dashboard/components/SearchInput.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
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

  function onFilterChange() {
    void probe.loadHistory(true);
  }
</script>

<section class="rx-card probe-result-card" aria-label="Probe history">
  <div class="probe-history-filters">
    <SearchInput
      id="probe-history-search"
      bind:value={probe.historyFilters.search}
      placeholder="Search target, claim, or model…"
      ariaLabel="Search probe history"
    />
    <select
      aria-label="Filter by mode"
      bind:value={probe.historyFilters.mode}
      onchange={onFilterChange}
    >
      <option value="">All modes</option>
      <option value="provider">Provider</option>
      <option value="model">Model / Combo</option>
      <option value="custom">Custom endpoint</option>
    </select>
    <select
      aria-label="Filter by protocol"
      bind:value={probe.historyFilters.protocol}
      onchange={onFilterChange}
    >
      <option value="">All protocols</option>
      <option value="chat_completions">Chat Completions</option>
      <option value="responses">Responses</option>
      <option value="messages">Messages</option>
    </select>
    <select
      aria-label="Filter by verdict"
      bind:value={probe.historyFilters.verdict}
      onchange={onFilterChange}
    >
      <option value="">All verdicts</option>
      <option value="verified">Verified</option>
      <option value="twin_match">Twin Match</option>
      <option value="same_family">Same Family</option>
      <option value="likely_substituted">Likely Substituted</option>
      <option value="inconsistent">Inconsistent</option>
      <option value="inconclusive">Inconclusive</option>
      <option value="unverifiable">Unverifiable</option>
      <option value="failed">Failed</option>
    </select>
    <select
      aria-label="Filter by UTC time range"
      bind:value={probe.historyFilters.timeRange}
      onchange={onFilterChange}
    >
      <option value="all">All time (UTC)</option>
      <option value="24h">Last 24h (UTC)</option>
      <option value="7d">Last 7d (UTC)</option>
      <option value="30d">Last 30d (UTC)</option>
    </select>
    <div style="display: flex; gap: 0.45rem;">
      <Button variant="secondary" size="sm" onclick={onFilterChange}>
        Apply
      </Button>
      <Button
        variant="danger"
        size="sm"
        icon={Trash2}
        disabled={!probe.historyPage || probe.historyPage.total === 0}
        onclick={() => (probe.clearModalOpen = true)}
      >
        Clear History
      </Button>
    </div>
  </div>

  {#if probe.historyError}
    <StatusBanner errorMsg={probe.historyError} />
  {/if}

  {#if probe.historyLoading}
    <p class="rx-muted">Loading probe history…</p>
  {:else if !probe.historyPage || probe.historyPage.items.length === 0}
    <p class="rx-muted">No probe runs recorded yet.</p>
  {:else}
    <div class="probe-table-wrap">
      <table class="probe-table">
        <thead>
          <tr>
            <th>Time (UTC)</th>
            <th>Mode</th>
            <th>Target</th>
            <th>Protocol</th>
            <th>Verdict</th>
            <th>Detected</th>
            <th>Confidence</th>
            <th>Rounds</th>
            <th></th>
          </tr>
        </thead>
        <tbody>
          {#each probe.historyPage.items as item (item.id)}
            <tr>
              <td>{formatUserDateTime(item.createdAt)}</td>
              <td>{modeLabel(item.mode)}</td>
              <td><code>{item.target}</code></td>
              <td>{protocolLabel(item.protocol)}</td>
              <td>
                <span class={`rx-badge ${verdictTone(item.verdict)}`}>
                  {verdictLabel(item.verdict)}
                </span>
              </td>
              <td>{item.topModel ?? '—'}</td>
              <td>{formatConfidence(item.confidence)}</td>
              <td>{item.rounds} ({item.validSamples})</td>
              <td>
                <Button
                  variant="secondary"
                  size="sm"
                  onclick={() => (probe.selectedHistoryRun = item)}
                >
                  Details
                </Button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>

    <div class="probe-pagination">
      <span class="rx-muted">
        Page {probe.historyPage.page} of {probe.historyPage.totalPages} ({probe.historyPage.total} runs)
      </span>
      <div style="display: flex; gap: 0.5rem;">
        <Button
          variant="secondary"
          size="sm"
          disabled={probe.historyPage.page <= 1}
          onclick={() => {
            probe.historyPageNum = Math.max(1, probe.historyPageNum - 1);
            void probe.loadHistory(false);
          }}
        >
          Previous
        </Button>
        <Button
          variant="secondary"
          size="sm"
          disabled={probe.historyPage.page >= probe.historyPage.totalPages}
          onclick={() => {
            probe.historyPageNum = probe.historyPageNum + 1;
            void probe.loadHistory(false);
          }}
        >
          Next
        </Button>
      </div>
    </div>
  {/if}
</section>

<ModalDialog
  open={probe.selectedHistoryRun !== null}
  title="Probe Run Details"
  placement="drawer"
  onclose={() => (probe.selectedHistoryRun = null)}
>
  {#if probe.selectedHistoryRun}
    {@const run = probe.selectedHistoryRun}
    <div style="display: flex; flex-direction: column; gap: 0.75rem;">
      <div><strong>Run ID:</strong> <code>{run.id}</code></div>
      <div><strong>Time (UTC):</strong> {run.createdAt}</div>
      <div><strong>Mode:</strong> {modeLabel(run.mode)}</div>
      <div><strong>Target:</strong> <code>{run.target}</code></div>
      <div><strong>Protocol:</strong> {protocolLabel(run.protocol)}</div>
      <div><strong>Claimed:</strong> <code>{run.claim}</code></div>
      <div><strong>Verdict:</strong> {verdictLabel(run.verdict)}</div>
      <div><strong>Top Model:</strong> {run.topModel ?? '—'}</div>
      <div><strong>Confidence:</strong> {formatConfidence(run.confidence)}</div>
      <div><strong>Reference Version:</strong> <code>{run.referenceVersion}</code></div>
      {#if run.roundsDetail && run.roundsDetail.length > 0}
        <div>
          <strong>Per-round top-3</strong>
          {#each run.roundsDetail as round}
            <div style="margin-top: 0.5rem;">
              <strong>Round {round.round}</strong> ({round.validSamples}/{round.totalSamples} valid)
              <ul>
                {#each round.top3 as c}
                  <li><code>{c.model}</code> — {formatConfidence(c.probability)}</li>
                {/each}
              </ul>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</ModalDialog>

<ModalDialog
  open={probe.clearModalOpen}
  title="Clear Probe History"
  closeDisabled={probe.clearingHistory}
  onclose={() => (probe.clearModalOpen = false)}
>
  <p>Are you sure you want to delete all recorded probe runs? This cannot be undone.</p>
  <div style="display: flex; justify-content: flex-end; gap: 0.6rem; margin-top: 1rem;">
    <Button
      variant="secondary"
      disabled={probe.clearingHistory}
      onclick={() => (probe.clearModalOpen = false)}
    >
      Cancel
    </Button>
    <Button
      variant="danger"
      loading={probe.clearingHistory}
      loadingLabel="Clearing…"
      onclick={() => void probe.confirmClearHistory()}
    >
      Clear History
    </Button>
  </div>
</ModalDialog>
