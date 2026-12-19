<script lang="ts">
  import { onMount } from 'svelte';
  import { APP_ROUTES } from '../../../lib/routes';
  import { configurationChecklist, copyApiPath, overviewCost, topModels } from '../logic/overview-pure';
  import { displayRequestModel, recentOverviewRequests } from '../logic/overview-live';
  import { dailyUsage, dailyBarWidths } from '../../usage/logic/daily-usage';
  import { dashboardSession } from '../state/dashboard-session.svelte';
  import { OverviewState } from '../state/overview-state.svelte';
  import StatusBanner from './StatusBanner.svelte';
  import './DashboardOverview.css';

  const overview = new OverviewState();
  let copyStatus = $state('');
  const checklist = $derived(configurationChecklist(overview.metrics.providers, overview.metrics.keys));
  const count = (value: number | null) => overview.loading ? '…' : value ?? '—';
  const days = $derived(dailyUsage(overview.week?.daily));
  const widths = $derived(dailyBarWidths(days, 'requests'));
  const models = $derived(topModels(overview.models ?? []));
  const inactiveProviders = $derived((overview.providers ?? []).filter((item) => item.enabled === 0));
  const recent = $derived(recentOverviewRequests(overview.snapshot?.recentRequests ?? []));

  async function copyPath() {
    copyStatus = await copyApiPath('/v1', navigator.clipboard)
      ? 'API path copied.' : 'Could not copy. Select the API path and copy it manually.';
  }

  onMount(() => {
    void overview.load();
    return overview.connectStream();
  });
</script>

<section class="rx-card overview-gateway" aria-labelledby="gateway-heading">
  <div>
    <h2 id="gateway-heading">Gateway</h2>
    <p role="status">API reachability: {dashboardSession.healthOk === null ? 'Checking…' : dashboardSession.healthOk ? 'Reachable' : 'Unreachable'}</p>
    <p class="rx-muted">This checks API reachability, not provider readiness.</p>
  </div>
  <div class="overview-endpoint">
    <label for="overview-api-path">API path</label>
    <div class="overview-path-row">
      <input id="overview-api-path" value="/v1" readonly />
      <button type="button" class="rx-btn secondary" onclick={copyPath}>Copy path</button>
    </div>
    <p class="rx-muted">Deployment base URL is unknown. Add this path to your deployment's client base URL.</p>
    {#if copyStatus}<p role="status">{copyStatus}</p>{/if}
  </div>
  <a href={APP_ROUTES.chat}>Open Local Chat &rarr;</a>
</section>

<StatusBanner errorMsg={overview.errorMsg} />

{#if overview.providers && inactiveProviders.length > 0}
  <section class="rx-card overview-alerts" aria-labelledby="overview-alerts-heading">
    <h2 id="overview-alerts-heading">Needs Attention</h2>
    <ul>{#each inactiveProviders as item}<li>{item.provider} has no enabled connection.</li>{/each}</ul>
  </section>
{/if}

{#if checklist}
  <section class="rx-card overview-checklist" aria-labelledby="overview-setup-heading">
    <h2 id="overview-setup-heading">Complete your configuration</h2>
    <p class="rx-muted">These steps reflect your current configuration.</p>
    <ul>
      {#if checklist.providers}<li><a href={APP_ROUTES.providers}>Add a provider connection</a></li>{/if}
      {#if checklist.keys}<li><a href={APP_ROUTES.keys}>Create a client API key</a></li>{/if}
      <li><a href={APP_ROUTES.chat}>Try a request in Local Chat</a></li>
    </ul>
  </section>
{/if}

<section class="overview-resources" aria-labelledby="quick-stats-heading">
  <h2 id="quick-stats-heading">Quick Stats <small>Today (UTC)</small></h2>
  <div class="rx-card metric-card overview-active"><span>Active Requests</span><strong>{overview.streamStatus === 'live' ? overview.snapshot?.activeRequests.length : '—'}</strong><span class="rx-muted">Current, not period-based</span></div>
  {#if overview.usageLoading}<p role="status">Loading usage…</p>
  {:else if !overview.today}<p role="status">Today's usage is unavailable.</p>
  {:else}
    {#if overview.today.totalRequests === 0}<p class="rx-muted">No usage recorded today.</p>{/if}
    <div class="rx-grid cols-3 overview-metrics">
      <div class="rx-card metric-card"><span>Requests</span><strong>{overview.today.totalRequests.toLocaleString()}</strong></div>
      <div class="rx-card metric-card"><span>Total Tokens (input + output)</span><strong>{(overview.today.totalPromptTokens + overview.today.totalCompletionTokens).toLocaleString()}</strong></div>
      <div class="rx-card metric-card"><span>Estimated Cost</span><strong>{overviewCost(overview.today.totalCost, overview.today.totalRequests)}</strong><span class="rx-muted">Pricing may be incomplete.</span></div>
    </div>
  {/if}
</section>

<section class="rx-card overview-providers" aria-labelledby="overview-providers-heading">
  <h2 id="overview-providers-heading">Provider Overview</h2>
  <a href={APP_ROUTES.providers}>Manage providers &rarr;</a>
  {#if overview.loading}<p>Loading providers…</p>
  {:else if !overview.providers}<p>Provider connections are unavailable.</p>
  {:else if overview.providers.length === 0}<p>No provider connections configured.</p>
  {:else}<ul>{#each overview.providers as item}<li><span>{item.provider}</span><strong>{item.enabled} / {item.total} enabled</strong></li>{/each}</ul>{/if}
</section>

<section class="rx-card overview-usage" aria-labelledby="overview-usage-heading">
  <h2 id="overview-usage-heading">Usage Overview <small>Last 7 days (UTC)</small></h2>
  <a href={APP_ROUTES.usage}>View Usage &rarr;</a>
  <div class="overview-usage-grid">
    <div>
      <h3>Daily requests</h3>
      {#if overview.usageLoading}<p>Loading…</p>
      {:else if !overview.week}<p>Daily usage is unavailable.</p>
      {:else if overview.week.totalRequests === 0}<p>No usage recorded in this period.</p>
      {:else if days.length === 0}<p>Daily usage is unavailable.</p>
      {:else}
        <ul class="overview-chart">
          {#each days as day, index}
            <li><span>{day.dateKey}</span><span class="overview-bar-track"><span class="overview-bar" style:width="{widths[index]}%"></span></span><strong>{day.requests ?? '—'}</strong></li>
          {/each}
        </ul>
      {/if}
    </div>
    <div>
      <h3>Models by requests</h3>
      {#if overview.usageLoading}<p>Loading…</p>
      {:else if !overview.models}<p>Model breakdown is unavailable.</p>
      {:else if overview.models.length === 0}<p>No usage recorded in this period.</p>
      {:else if overview.modelsTruncated}<p>Request ranking unavailable: the model breakdown is truncated. See Usage for details.</p>
      {:else}
        <ol class="overview-models">{#each models as model}<li><span>{model.label}</span><strong>{model.requests.toLocaleString()} requests</strong></li>{/each}</ol>
      {/if}
    </div>
  </div>
</section>

<section class="rx-card overview-live" aria-labelledby="overview-live-heading">
  <h2 id="overview-live-heading">Live Activity</h2>
  <p role="status">Connection: {overview.streamStatus === 'live' ? 'Live' : overview.streamStatus === 'reconnecting' ? 'Reconnecting' : 'Connecting'}</p>
  {#if recent.length === 0}<p class="rx-muted">No recent requests received.</p>{:else}<ul>{#each recent as request}<li><span>{request.provider ?? 'Unknown provider'}</span><strong>{displayRequestModel(request.requestedModel, request.model)}</strong><span class="rx-muted">{request.status}</span></li>{/each}</ul>{/if}
</section>

<section class="overview-resources" aria-labelledby="overview-resources-heading">
  <h2 id="overview-resources-heading">Resources</h2>
  <div class="rx-grid cols-3 overview-metrics">
    <div class="rx-card metric-card">
      <span class="rx-muted">Provider Connections</span>
      <strong>{count(overview.metrics.providers)}</strong>
      <a href={APP_ROUTES.providers}>Manage providers &rarr;</a>
    </div>
    <div class="rx-card metric-card">
      <span class="rx-muted">Provider Nodes</span>
      <strong>{count(overview.metrics.nodes)}</strong>
      <a href={APP_ROUTES.providers}>Configure nodes &rarr;</a>
    </div>
    <div class="rx-card metric-card">
      <span class="rx-muted">Client API Keys</span>
      <strong>{count(overview.metrics.keys)}</strong>
      <a href={APP_ROUTES.keys}>Manage keys &rarr;</a>
    </div>
    <div class="rx-card metric-card">
      <span class="rx-muted">Aliases / Combos</span>
      <strong>{count(overview.metrics.aliases)} / {count(overview.metrics.combos)}</strong>
      <a href={APP_ROUTES.models}>Routing rules &rarr;</a>
    </div>
    <div class="rx-card metric-card">
      <span class="rx-muted">Proxy Pools</span>
      <strong>{count(overview.metrics.proxyPools)}</strong>
      <a href={APP_ROUTES.proxyPools}>Manage pools &rarr;</a>
    </div>
    <div class="rx-card metric-card">
      <span class="rx-muted">Metered Requests (Tokens)</span>
      <strong>{count(overview.metrics.totalRequests)} ({count(overview.metrics.totalTokens)})</strong>
      <a href={APP_ROUTES.usage}>Inspect usage &rarr;</a>
    </div>
  </div>
</section>
