<script lang="ts">
  import Button from '../components/Button.svelte';
  import { onMount } from 'svelte';
  import { APP_ROUTES } from '../../../lib/routes';
  import { clientBaseUrl, configurationChecklist, copyApiPath, overviewCost, topModels } from '../logic/overview-pure';
  import { displayProvider, displayRequestModel, recentOverviewRequests } from '../logic/overview-live';
  import { formatRelativeAge } from '../../usage/logic/topology';
  import { dailyUsage, buildAreaChartGeometry } from '../../usage/logic/daily-usage';
  import { Activity, ArrowUpRight, Coins, Layers, Radio } from '@lucide/svelte';
  import { dashboardSession } from '../state/dashboard-session.svelte';
  import { OverviewState } from '../state/overview-state.svelte';
  import StatusBanner from './StatusBanner.svelte';
  import './DashboardOverview.css';

  const overview = new OverviewState();
  let copyStatus = $state('');
  let copyFailed = $state(false);
  const checklist = $derived(configurationChecklist(overview.metrics.providers, overview.metrics.keys));
  const days = $derived(dailyUsage(overview.week?.daily));
  const chart = $derived(buildAreaChartGeometry(days, 'requests', 720, 220));
  const models = $derived(topModels(overview.models ?? []));
  const inactiveProviders = $derived((overview.providers ?? []).filter((item) => item.enabled === 0));
  const recent = $derived(recentOverviewRequests(overview.snapshot?.recentRequests ?? []));
  const modelDetails = $derived(overview.modelDetails ?? []);
  let nowMs = $state(Date.now());
  const activityStatus = (status: number) => status === 429 ? 'Rate limited (429)' : status >= 200 && status < 300 ? 'Succeeded' : status >= 400 ? `Failed (${status})` : status > 0 ? `Status ${status}` : 'Unknown status';
  const activityTokens = (request: typeof recent[number]) => {
    const total = request.promptTokens + request.completionTokens;
    return `${total.toLocaleString()} tokens${request.cachedTokens > 0 ? ` · ${request.cachedTokens.toLocaleString()} cached` : ''}`;
  };
  $effect(() => {
    if (recent.length === 0) return;
    nowMs = Date.now();
    const timer = setInterval(() => { nowMs = Date.now(); }, 1000);
    return () => clearInterval(timer);
  });
  const routing = $derived(overview.routing);
  const endpoint = $derived(clientBaseUrl(overview.gatewayOrigin));
  const gatewayLabel = $derived(dashboardSession.healthOk === null ? 'Checking' : dashboardSession.healthOk ? 'Online' : 'Offline');
  const knownStrategy = (kind: string) => kind === 'fallback' ? 'Fallback' : kind === 'round-robin' ? 'Round Robin' : '';

  async function copyPath() {
    const copied = await copyApiPath(endpoint.value, navigator.clipboard);
    copyFailed = !copied;
    copyStatus = copied
      ? `${endpoint.label} copied.` : `Could not copy. Select the ${endpoint.label} and copy it manually.`;
  }

  onMount(() => {
    void overview.load();
    return overview.connectStream();
  });
</script>

<section class="rx-card overview-gateway" class:offline={gatewayLabel === 'Offline'} class:checking={gatewayLabel === 'Checking'} aria-labelledby="gateway-heading">
  <div class="overview-gateway-status" role="status"><span class:offline={gatewayLabel === 'Offline'} class:checking={gatewayLabel === 'Checking'} class="overview-gateway-dot" aria-hidden="true"></span><h2 id="gateway-heading">Gateway {gatewayLabel}</h2></div>
  <div class="overview-endpoint"><span class="overview-endpoint-label">{endpoint.label}</span><code>{endpoint.value}</code><Button type="button" variant="secondary" size="sm" onclick={copyPath}>Copy</Button>{#if copyStatus}<span role="status" class:error={copyFailed} class="overview-copy-status">{copyStatus}</span>{/if}</div>
  <a class="rx-btn small" href={APP_ROUTES.playground}>Test Chat</a>
</section>

<StatusBanner errorMsg={overview.errorMsg} />

{#if checklist}
  <section class="rx-card overview-checklist" aria-labelledby="overview-setup-heading">
    <h2 id="overview-setup-heading">Complete your configuration</h2>
    <p class="rx-muted">These steps reflect your current configuration.</p>
    <ul>
      {#if checklist.providers}<li><a href={`${APP_ROUTES.providers}?target=connections`}>Add a provider connection</a></li>{/if}
      {#if checklist.keys}<li><a href={`${APP_ROUTES.keys}?target=list`}>Create a client API key</a></li>{/if}
      <li><a href={APP_ROUTES.playground}>Try a request in Playground</a></li>
    </ul>
  </section>
{/if}

<section class="overview-stats" aria-labelledby="quick-stats-heading">
  <h2 id="quick-stats-heading">Quick Stats <small>Today (UTC)</small></h2>
  {#if overview.usageLoading}<p role="status">Loading usage…</p>
  {:else if !overview.today}<p role="status">Today's usage is unavailable.</p>
  {:else if overview.today.totalRequests === 0}<p class="rx-muted">No usage recorded today.</p>{/if}
  <div class="overview-kpis">
    <div class="rx-card metric-card"><span>Requests <ArrowUpRight size={18} aria-hidden="true" /></span><strong>{overview.today?.totalRequests.toLocaleString() ?? '—'}</strong><small>Today (UTC)</small></div>
    <div class="rx-card metric-card"><span>Total Tokens <Layers size={18} aria-hidden="true" /></span><strong>{overview.today ? (overview.today.totalPromptTokens + overview.today.totalCompletionTokens).toLocaleString() : '—'}</strong><small>Input + output</small></div>
    <div class="rx-card metric-card"><span>Estimated Cost <Coins size={18} aria-hidden="true" /></span><strong>{overview.today ? overviewCost(overview.today.totalCost, overview.today.totalRequests) : '—'}</strong><small>Pricing may be incomplete.</small></div>
    <div class="rx-card metric-card overview-active"><span>Active Requests <Radio size={18} aria-hidden="true" /></span><strong>{overview.streamStatus === 'live' ? overview.snapshot?.activeRequests.length ?? '—' : '—'}</strong><small>Current, not period-based</small></div>
  </div>
</section>

<div class="overview-section-grid">
  <section class="rx-card overview-usage" aria-labelledby="overview-usage-heading">
    <div class="overview-card-title"><h2 id="overview-usage-heading">Usage Overview</h2><a href={`${APP_ROUTES.usage}?target=chart`}>View Usage &rarr;</a></div>
    <p class="rx-muted">Daily requests · Last 7 days (UTC)</p>
    {#if overview.usageLoading}<p>Loading…</p>
    {:else if !overview.week}<p>Daily usage is unavailable.</p>
    {:else if overview.week.totalRequests === 0}<p>No usage recorded in this period.</p>
    {:else if days.length === 0 || days.some((day) => day.requests === null)}<p>Daily usage is unavailable.</p>
    {:else}
      <svg class="overview-plot" viewBox="0 0 720 220" aria-hidden="true">
        {#each chart.yTicks as tick}<line x1={chart.plotLeft} x2={chart.plotRight} y1={tick.y} y2={tick.y} /><text x="2" y={tick.y + 4}>{tick.label}</text>{/each}
        <path class="overview-area" d={chart.areaPath} /><path class="overview-line" d={chart.linePath} />
        {#each chart.points as point}<circle cx={point.x} cy={point.y} r="3" /><text x={point.x} y="215" text-anchor="middle">{point.dateKey.slice(5)}</text>{/each}
      </svg>
      <ul class="overview-chart overview-visually-hidden">{#each days as day}<li>{day.dateKey}: {day.requests} requests</li>{/each}</ul>
    {/if}
  </section>
  <section class="rx-card overview-top-models" aria-labelledby="overview-models-heading">
    <div class="overview-card-title"><h2 id="overview-models-heading">Top Models</h2><a href={`${APP_ROUTES.usage}?tab=breakdown&target=models`}>View Usage &rarr;</a></div>
    <p class="rx-muted">Models by requests · Last 7 days (UTC)</p>
    {#if overview.usageLoading}<p>Loading…</p>
    {:else if !overview.models}<p>Model breakdown is unavailable.</p>
    {:else if overview.models.length === 0}<p>No usage recorded in this period.</p>
    {:else if overview.modelsTruncated}<p>Request ranking unavailable: the model breakdown is truncated. See Usage for details.</p>
    {:else}<ol class="overview-models">{#each models as model, index}<li><span class="overview-rank">{String(index + 1).padStart(2, '0')}</span><strong>{model.label}</strong><span>{model.requests.toLocaleString()} requests</span></li>{/each}</ol>{/if}
  </section>
</div>

<div class="overview-section-grid">
  <section class="rx-card overview-providers" aria-labelledby="overview-providers-heading">
    <div class="overview-card-title"><h2 id="overview-providers-heading">Provider Overview</h2><a href={`${APP_ROUTES.providers}?target=connections`}>Manage providers &rarr;</a></div>
    <p class="rx-muted">Configured connections</p>
    {#if overview.loading}<p>Loading providers…</p>
    {:else if !overview.providers}<p>Provider connections are unavailable.</p>
    {:else if overview.providers.length === 0}<p>No provider connections configured.</p>
    {:else}<ul>{#each overview.providers as item}<li><a href={`${APP_ROUTES.providers}?provider=${encodeURIComponent(item.provider)}`}><strong>{displayProvider(item.provider, overview.providerLabels)}</strong></a><span class:off={item.enabled === 0} class="overview-pill">{item.enabled} / {item.total} enabled</span></li>{/each}</ul>{/if}
    {#if overview.providers && inactiveProviders.length > 0}
      <section class="overview-alerts" aria-labelledby="overview-alerts-heading"><h3 id="overview-alerts-heading">Needs Attention</h3><ul>{#each inactiveProviders as item}<li>{displayProvider(item.provider, overview.providerLabels)} has no enabled connection.</li>{/each}</ul></section>
    {/if}
  </section>
<section class="rx-card overview-routing" aria-labelledby="overview-routing-heading">
  <div class="overview-card-title"><h2 id="overview-routing-heading">Routing Overview</h2><a href={APP_ROUTES.models}>Manage &rarr;</a></div>
  {#if overview.loading && !routing}<p role="status">Loading routing…</p>
  {:else if !routing}<p role="status">Routing information is unavailable.</p>
  {:else if routing.combos.length === 0 && routing.aliases.length === 0}<p class="rx-muted">No combos or aliases configured.</p>
  {:else}
    <div class="overview-routing-summary"><span>{routing.combos.length} combo{routing.combos.length === 1 ? '' : 's'}</span><span>{routing.aliases.length} alias{routing.aliases.length === 1 ? '' : 'es'}</span></div>
    <ul class="overview-routing-list">
      {#each routing.combos as combo (combo.id)}<li><a href={`${APP_ROUTES.models}?combo=${encodeURIComponent(combo.id)}`}><strong>{combo.name}</strong></a><span>{knownStrategy(combo.kind) ? `${knownStrategy(combo.kind)} · ` : ''}{combo.modelCount} model{combo.modelCount === 1 ? '' : 's'}</span></li>{/each}
      {#each routing.aliases as alias (alias.name)}<li><a href={`${APP_ROUTES.models}?tab=aliases&alias=${encodeURIComponent(alias.name)}`}><strong>{alias.name}</strong></a><span>→ {alias.target}</span></li>{/each}
    </ul>
  {/if}
</section>

</div>

<section class="rx-card overview-live" aria-labelledby="overview-live-heading">
  <div class="overview-card-title"><h2 id="overview-live-heading">Live Activity</h2><p class="overview-pill" class:off={overview.streamStatus === 'disconnected'} class:neutral={overview.streamStatus === 'connecting' || overview.streamStatus === 'reconnecting'} role="status">Connection: {overview.streamStatus === 'live' ? 'Live' : overview.streamStatus === 'reconnecting' ? 'Reconnecting' : overview.streamStatus === 'disconnected' ? 'Disconnected' : 'Connecting'}</p></div>
  <p class="rx-muted">Recent request stream</p>
  {#if recent.length === 0}<p class="rx-muted">No recent requests received.</p>{:else}<ul>{#each recent as request}<li>
    <span class="overview-live-provider"><Activity size={16} aria-hidden="true" /> {displayProvider(request.provider, overview.providerLabels)}</span>
    <strong class="overview-live-model">{displayRequestModel(request.requestedModel, request.model, modelDetails)}</strong>
    <span class="overview-live-meta">{activityTokens(request)}</span>
    <span class="overview-live-age">{formatRelativeAge(request.timestamp, nowMs)}</span>
    <span class:off={request.status >= 400} class:neutral={request.status < 200 || (request.status >= 300 && request.status < 400)} class="overview-pill overview-live-status">{activityStatus(request.status)}</span>
    <a class="overview-live-link" href={`${APP_ROUTES.usage}?tab=details&target=request-details`}>Usage details &rarr;</a>
  </li>{/each}</ul>{/if}
</section>
