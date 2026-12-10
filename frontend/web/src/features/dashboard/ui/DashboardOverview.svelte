<script lang="ts">
  import { onMount } from 'svelte';
  import { APP_ROUTES } from '../../../lib/routes';
  import StatusBanner from './StatusBanner.svelte';
  import { fetchOverviewMetrics, type OverviewMetrics } from '../services/overview-api';
  import './DashboardOverview.css';

  let loading = $state(true);
  let errorMsg = $state('');
  let metrics: OverviewMetrics = $state({
    providers: 0,
    nodes: 0,
    keys: 0,
    aliases: 0,
    combos: 0,
    proxyPools: 0,
    totalRequests: 0,
    totalTokens: 0
  });

  onMount(async () => {
    const result = await fetchOverviewMetrics();
    metrics = result.metrics;
    errorMsg = result.error;
    loading = false;
  });
</script>

<StatusBanner {errorMsg} />

<section class="rx-grid cols-3 overview-metrics" aria-label="Gateway summary">
  <div class="rx-card metric-card">
    <span class="rx-muted">Provider Connections</span>
    <strong>{loading ? '…' : metrics.providers}</strong>
    <a href={APP_ROUTES.providers}>Manage providers &rarr;</a>
  </div>
  <div class="rx-card metric-card">
    <span class="rx-muted">Provider Nodes</span>
    <strong>{loading ? '…' : metrics.nodes}</strong>
    <a href={APP_ROUTES.providers}>Configure nodes &rarr;</a>
  </div>
  <div class="rx-card metric-card">
    <span class="rx-muted">Client API Keys</span>
    <strong>{loading ? '…' : metrics.keys}</strong>
    <a href={APP_ROUTES.keys}>Manage keys &rarr;</a>
  </div>
  <div class="rx-card metric-card">
    <span class="rx-muted">Aliases / Combos</span>
    <strong>{loading ? '…' : `${metrics.aliases} / ${metrics.combos}`}</strong>
    <a href={APP_ROUTES.models}>Routing rules &rarr;</a>
  </div>
  <div class="rx-card metric-card">
    <span class="rx-muted">Proxy Pools</span>
    <strong>{loading ? '…' : metrics.proxyPools}</strong>
    <a href={APP_ROUTES.proxyPools}>Manage pools &rarr;</a>
  </div>
  <div class="rx-card metric-card">
    <span class="rx-muted">Metered Requests (Tokens)</span>
    <strong>{loading ? '…' : `${metrics.totalRequests} (${metrics.totalTokens})`}</strong>
    <a href={APP_ROUTES.usage}>Inspect usage &rarr;</a>
  </div>
</section>
