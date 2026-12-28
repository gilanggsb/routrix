<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { RefreshCw } from '@lucide/svelte';
  import type { UsageHistoryItem } from '../../../lib/api-client';
  import { formatUserDateTime, formatUserTimeZoneLabel } from '../../../lib/datetime';
  import { formatEstimatedUsd } from '../logic/daily-usage';
  import type { UsageHistoryPagination } from '../services/usage-api';

  interface Props {
    history: UsageHistoryItem[];
    loading: boolean;
    pagination: UsageHistoryPagination | null;
    error: string;
    onpage: (page: number) => void;
    onrefresh: () => void;
  }

  let { history, loading, pagination, error, onpage, onrefresh }: Props = $props();
  const timeZoneLabel = formatUserTimeZoneLabel();
</script>

<section class="rx-card" aria-labelledby="history-heading">
  <div class="usage-section-heading compact history-heading-row">
    <h2 id="history-heading">Recent Usage History</h2>
    <Button
      unstyled
      class="rx-icon-btn"
      type="button"
      disabled={loading}
      onclick={onrefresh}
      aria-label="Refresh"
      title="Refresh"
    >
      <RefreshCw size={15} />
    </Button>
  </div>
  <div class="rx-table-wrap history-table-wrap">
    <table class="rx-table usage-history-table">
      <thead>
        <tr>
          <th title={`Local time (${timeZoneLabel})`}>Time</th>
          <th>Endpoint</th>
          <th>Provider</th>
          <th>Model</th>
          <th class="num">Prompt</th>
          <th class="num">Completion</th>
          <th class="num">Estimated cost (USD)</th>
        </tr>
      </thead>
      <tbody>
        {#if loading}
          <tr><td colspan="7" class="rx-muted">Loading usage history…</td></tr>
        {:else if error}
          <tr><td colspan="7" class="rx-muted">Usage history is unavailable.</td></tr>
        {:else if history.length === 0}
          <tr><td colspan="7" class="rx-muted">No gateway requests recorded yet.</td></tr>
        {:else}
          {#each history as row}
            <tr>
              <td class="rx-mono usage-time-cell" title={row.timestamp}>
                {formatUserDateTime(row.timestamp)}
              </td>
              <td class="rx-mono history-endpoint-cell" title={row.endpoint ?? '-'}>
                {row.endpoint ?? '-'}
              </td>
              <td>
                <span class="rx-badge history-provider-badge" title={row.provider ?? '-'}>
                  {row.provider ?? '-'}
                </span>
              </td>
              <td class="rx-mono history-model-cell">
                <div class="usage-model-inline">
                  <span class="usage-model-text" title={row.model ?? '-'}>{row.model ?? '-'}</span>
                  {#if row.requestedModel}
                    <span class="via-badge">via {row.requestedModel}</span>
                  {/if}
                </div>
              </td>
              <td class="num">{row.promptTokens}</td>
              <td class="num">{row.completionTokens}</td>
              <td class="num">{formatEstimatedUsd(row.cost)}</td>
            </tr>
          {/each}
        {/if}
      </tbody>
    </table>
  </div>
  {#if pagination}
    <nav class="usage-pagination" aria-label="Usage history pagination">
      <Button variant="secondary" size="sm" type="button" disabled={loading || pagination.page <= 1} onclick={() => onpage(pagination!.page - 1)}>Previous</Button>
      <span aria-live="polite">Page {pagination.totalPages === 0 ? 0 : pagination.page} of {pagination.totalPages} · {pagination.total} requests</span>
      <Button variant="secondary" size="sm" type="button" disabled={loading || pagination.page >= pagination.totalPages} onclick={() => onpage(pagination!.page + 1)}>Next</Button>
    </nav>
  {/if}
</section>
