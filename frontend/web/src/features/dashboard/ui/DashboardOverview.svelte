<script lang="ts">
  import { onMount } from 'svelte';
  import { APP_ROUTES } from '../../../lib/routes';
  import { OverviewState } from '../state/overview-state.svelte';
  import StatusBanner from './StatusBanner.svelte';
  import './DashboardOverview.css';

  const state = new OverviewState();

  onMount(() => {
    void state.load();
  });
</script>

<StatusBanner errorMsg={state.errorMsg} />

<section class="rx-grid cols-3 overview-metrics" aria-label="Gateway summary">
  <div class="rx-card metric-card">
    <span class="rx-muted">Provider Connections</span>
    <strong>{state.loading ? '…' : state.metrics.providers}</strong>
    <a href={APP_ROUTES.providers}>Manage providers &rarr;</a>
  </div>
  <div class="rx-card metric-card">
    <span class="rx-muted">Provider Nodes</span>
    <strong>{state.loading ? '…' : state.metrics.nodes}</strong>
    <a href={APP_ROUTES.providers}>Configure nodes &rarr;</a>
  </div>
  <div class="rx-card metric-card">
    <span class="rx-muted">Client API Keys</span>
    <strong>{state.loading ? '…' : state.metrics.keys}</strong>
    <a href={APP_ROUTES.keys}>Manage keys &rarr;</a>
  </div>
  <div class="rx-card metric-card">
    <span class="rx-muted">Aliases / Combos</span>
    <strong>{state.loading ? '…' : `${state.metrics.aliases} / ${state.metrics.combos}`}</strong>
    <a href={APP_ROUTES.models}>Routing rules &rarr;</a>
  </div>
  <div class="rx-card metric-card">
    <span class="rx-muted">Proxy Pools</span>
    <strong>{state.loading ? '…' : state.metrics.proxyPools}</strong>
    <a href={APP_ROUTES.proxyPools}>Manage pools &rarr;</a>
  </div>
  <div class="rx-card metric-card">
    <span class="rx-muted">Metered Requests (Tokens)</span>
    <strong>{state.loading ? '…' : `${state.metrics.totalRequests} (${state.metrics.totalTokens})`}</strong>
    <a href={APP_ROUTES.usage}>Inspect usage &rarr;</a>
  </div>
</section>
