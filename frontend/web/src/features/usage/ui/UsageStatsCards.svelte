<script lang="ts">
  import type { UsageStatsResponse } from '../../../lib/api-client';

  interface Props {
    stats: UsageStatsResponse | null;
    loading: boolean;
  }

  let { stats, loading }: Props = $props();
</script>

<section class="rx-grid cols-3" aria-label="Usage Totals">
  <div class="rx-card stat-card">
    <span class="rx-muted">Total Requests</span>
    <strong>{loading ? '…' : stats?.totalRequests ?? 0}</strong>
  </div>
  <div class="rx-card stat-card">
    <span class="rx-muted">Prompt / Completion Tokens</span>
    <strong>
      {loading ? '…' : `${stats?.totalPromptTokens ?? 0} / ${stats?.totalCompletionTokens ?? 0}`}
    </strong>
  </div>
  <div class="rx-card stat-card">
    <span class="rx-muted">Estimated Cost</span>
    <strong>{loading ? '…' : `$${(stats?.totalCost ?? 0).toFixed(4)}`}</strong>
  </div>
</section>
