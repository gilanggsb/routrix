<script lang="ts">
  import type { UsageStatsResponse } from '../../../lib/api-client';
  import { formatCostUsd } from '../logic/usage-pure';

  interface Props {
    stats: UsageStatsResponse | null;
    loading: boolean;
  }

  let { stats, loading }: Props = $props();
</script>

<section class="usage-kpi-grid" aria-label="Usage Totals">
  <div class="rx-card stat-card kpi-requests">
    <span class="kpi-label">Total Requests</span>
    <strong>{loading ? '…' : stats ? stats.totalRequests.toLocaleString('en-US') : '—'}</strong>
  </div>
  <div class="rx-card stat-card kpi-input">
    <span class="kpi-label">Total Input Tokens</span>
    <strong>{loading ? '…' : stats ? stats.totalPromptTokens.toLocaleString('en-US') : '—'}</strong>
  </div>
  <div class="rx-card stat-card kpi-cached">
    <span class="kpi-label">Cached Tokens</span>
    <strong>{loading ? '…' : stats ? (stats.totalCachedTokens ?? 0).toLocaleString('en-US') : '—'}</strong>
  </div>
  <div class="rx-card stat-card kpi-output">
    <span class="kpi-label">Output Tokens</span>
    <strong>{loading ? '…' : stats ? stats.totalCompletionTokens.toLocaleString('en-US') : '—'}</strong>
  </div>
  <div class="rx-card stat-card kpi-cost">
    <span class="kpi-label">Est. Cost</span>
    <strong>{loading ? '…' : stats ? `~${formatCostUsd(stats)}` : '—'}</strong>
    <span class="kpi-hint">Estimated, not actual billing</span>
  </div>
</section>
