<script lang="ts">
  import type { UsageHistoryItem } from '../../../lib/api-client';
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
</script>

<section class="rx-card" aria-labelledby="history-heading">
  <div class="rx-actions">
    <h2 id="history-heading">Recent Usage History</h2>
    <button class="rx-btn secondary small" type="button" onclick={onrefresh} disabled={loading}>
      Refresh
    </button>
  </div>
  <div class="rx-table-wrap">
    <table class="rx-table">
        <thead>
          <tr>
            <th>Time</th>
            <th>Endpoint</th>
            <th>Provider</th>
            <th>Model</th>
            <th>Prompt</th>
            <th>Completion</th>
            <th>Estimated cost (USD)</th>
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
              <td class="rx-mono">{row.timestamp}</td>
              <td class="rx-mono">{row.endpoint ?? '-'}</td>
              <td><span class="rx-badge">{row.provider ?? '-'}</span></td>
              <td class="rx-mono">{row.model ?? '-'}</td>
              <td>{row.promptTokens}</td>
              <td>{row.completionTokens}</td>
              <td>{formatEstimatedUsd(row.cost)}</td>
            </tr>
          {/each}
          {/if}
        </tbody>
      </table>
    </div>
  {#if pagination}
    <nav class="usage-pagination" aria-label="Usage history pagination">
      <button class="rx-btn secondary small" type="button" disabled={loading || pagination.page <= 1} onclick={() => onpage(pagination!.page - 1)}>Previous</button>
      <span aria-live="polite">Page {pagination.totalPages === 0 ? 0 : pagination.page} of {pagination.totalPages} · {pagination.total} requests</span>
      <button class="rx-btn secondary small" type="button" disabled={loading || pagination.page >= pagination.totalPages} onclick={() => onpage(pagination!.page + 1)}>Next</button>
    </nav>
  {/if}
</section>
