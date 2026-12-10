<script lang="ts">
  import { onMount } from 'svelte';
  import DashboardShell from '../../features/dashboard/components/DashboardShell.svelte';
  import { apiRequest, type UsageStatsResponse } from '../../lib/api-client';
  import './dashboard.css';

  let loading = $state(true);
  let errorMsg = $state('');
  let metrics = $state({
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
    const [prov, nodes, keys, models, combos, pools, usage] = await Promise.all([
      apiRequest<{ connections: unknown[] }>('/api/providers'),
      apiRequest<{ nodes: unknown[] }>('/api/provider-nodes'),
      apiRequest<{ apiKeys: unknown[] }>('/api/keys'),
      apiRequest<{ aliases: Record<string, string> }>('/api/models'),
      apiRequest<{ combos: unknown[] }>('/api/combos'),
      apiRequest<{ proxyPools: unknown[] }>('/api/proxy-pools'),
      apiRequest<UsageStatsResponse>('/api/usage/stats')
    ]);

    loading = false;
    const failed = [prov, nodes, keys, models, combos, pools, usage].find((r) => !r.ok);
    if (failed && !failed.ok) {
      errorMsg = failed.error;
    }
    metrics = {
      providers: prov.ok ? prov.data.connections.length : 0,
      nodes: nodes.ok ? nodes.data.nodes.length : 0,
      keys: keys.ok ? keys.data.apiKeys.length : 0,
      aliases: models.ok ? Object.keys(models.data.aliases).length : 0,
      combos: combos.ok ? combos.data.combos.length : 0,
      proxyPools: pools.ok ? pools.data.proxyPools.length : 0,
      totalRequests: usage.ok ? usage.data.totalRequests : 0,
      totalTokens: usage.ok
        ? usage.data.totalPromptTokens + usage.data.totalCompletionTokens
        : 0
    };
  });
</script>

<svelte:head>
  <title>Overview | Routrix</title>
</svelte:head>

<DashboardShell
  title="Core Overview"
  subtitle="Authenticated management summary across providers, keys, routing aliases, proxy pools, and metered usage."
>
  {#if errorMsg}
    <div class="rx-banner error" role="alert">{errorMsg}</div>
  {/if}

  <section class="rx-grid cols-3 overview-metrics" aria-label="Gateway summary">
    <div class="rx-card metric-card">
      <span class="rx-muted">Provider Connections</span>
      <strong>{loading ? '…' : metrics.providers}</strong>
      <a href="/dashboard/providers">Manage providers &rarr;</a>
    </div>
    <div class="rx-card metric-card">
      <span class="rx-muted">Provider Nodes</span>
      <strong>{loading ? '…' : metrics.nodes}</strong>
      <a href="/dashboard/providers">Configure nodes &rarr;</a>
    </div>
    <div class="rx-card metric-card">
      <span class="rx-muted">Client API Keys</span>
      <strong>{loading ? '…' : metrics.keys}</strong>
      <a href="/dashboard/keys">Manage keys &rarr;</a>
    </div>
    <div class="rx-card metric-card">
      <span class="rx-muted">Aliases / Combos</span>
      <strong>{loading ? '…' : `${metrics.aliases} / ${metrics.combos}`}</strong>
      <a href="/dashboard/models">Routing rules &rarr;</a>
    </div>
    <div class="rx-card metric-card">
      <span class="rx-muted">Proxy Pools</span>
      <strong>{loading ? '…' : metrics.proxyPools}</strong>
      <a href="/dashboard/proxy-pools">Manage pools &rarr;</a>
    </div>
    <div class="rx-card metric-card">
      <span class="rx-muted">Metered Requests (Tokens)</span>
      <strong>{loading ? '…' : `${metrics.totalRequests} (${metrics.totalTokens})`}</strong>
      <a href="/dashboard/usage">Inspect usage &rarr;</a>
    </div>
  </section>
</DashboardShell>
