<script lang="ts">
  import type { UsageStatsResponse } from '../../../lib/api-client';
  import { formatCostUsd, formatTokensSummary } from '../logic/usage-pure';

  interface Props {
    stats: UsageStatsResponse | null;
    loading: boolean;
  }

  let { stats, loading }: Props = $props();
</script>

<section class="rx-grid cols-3" aria-label="Usage Totals">
  <div class="rx-card stat-card">
    <span class="rx-muted">Total Requests</span>
    <strong>{loading ? '…' : stats ? stats.totalRequests : '—'}</strong>
  </div>
  <div class="rx-card stat-card">
    <span class="rx-muted">Prompt / Completion Tokens</span>
    <strong>
      {loading ? '…' : stats ? formatTokensSummary(stats) : '—'}
    </strong>
  </div>
  <div class="rx-card stat-card">
    <span class="rx-muted">Estimated Cost</span>
    <strong>{loading ? '…' : stats ? formatCostUsd(stats) : '—'}</strong>
  </div>
</section>
