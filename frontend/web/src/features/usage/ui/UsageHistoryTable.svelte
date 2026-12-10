<script lang="ts">
  import type { UsageHistoryItem } from '../../../lib/api-client';

  interface Props {
    history: UsageHistoryItem[];
    loading: boolean;
    onrefresh: () => void;
  }

  let { history, loading, onrefresh }: Props = $props();
</script>

<section class="rx-card" aria-labelledby="history-heading">
  <div class="rx-actions">
    <h2 id="history-heading">Recent Usage History</h2>
    <button class="rx-btn secondary small" type="button" onclick={onrefresh} disabled={loading}>
      Refresh
    </button>
  </div>
  {#if loading}
    <p class="rx-muted">Loading usage history…</p>
  {:else if history.length === 0}
    <p class="rx-muted">No gateway requests recorded yet.</p>
  {:else}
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
          </tr>
        </thead>
        <tbody>
          {#each history as row}
            <tr>
              <td class="rx-mono">{row.timestamp}</td>
              <td class="rx-mono">{row.endpoint ?? '-'}</td>
              <td><span class="rx-badge">{row.provider ?? '-'}</span></td>
              <td class="rx-mono">{row.model ?? '-'}</td>
              <td>{row.promptTokens}</td>
              <td>{row.completionTokens}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</section>
