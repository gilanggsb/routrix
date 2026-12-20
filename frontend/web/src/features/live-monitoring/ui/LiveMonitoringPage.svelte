<script lang="ts">
  import { onMount } from 'svelte';
  import { Activity } from '@lucide/svelte';
  import { MonitoringState } from '../state/monitoring.svelte.ts';
  import ActiveStreamsChart from './ActiveStreamsChart.svelte';
  import LiveInspectorPanel from './LiveInspectorPanel.svelte';
  import SystemHealthPanel from './SystemHealthPanel.svelte';
  import './LiveMonitoringPage.css';
  const monitorState = new MonitoringState();
  let tab = $state('overview');
  let inspectedRequestId = $state<number | null>(null);
  const requests = $derived([...(monitorState.snapshot?.activeRequests ?? []), ...(monitorState.snapshot?.recentRequests ?? [])]);
  onMount(() => monitorState.mount());
  function inspectRequest(requestId: number | null) { inspectedRequestId = requestId; tab = 'inspector'; }
</script>

<div class="monitor-page">
  <div class="monitor-intro"><div><p class="rx-eyebrow">OBSERVABILITY</p><h2>Live monitoring</h2><p>Watch gateway activity, inspect request routing, and check system health.</p></div><div class="monitor-actions"><span class="stream-status"><Activity size={15} aria-hidden="true" />{monitorState.status}</span><button class="rx-btn secondary" type="button" aria-pressed={monitorState.paused} onclick={monitorState.togglePause}>{monitorState.paused ? 'Resume updates' : 'Pause updates'}</button></div></div>
  {#if monitorState.error}<div class="monitor-alert" role="alert">{monitorState.error} Changes will appear after reconnect.</div>{/if}
  <div class="monitor-tabs" role="tablist" aria-label="Monitoring views">{#each [['overview', 'Overview'], ['inspector', 'Live Inspector'], ['health', 'System Health']] as item}<button id={item[0] === 'inspector' ? 'inspector-tab' : undefined} class:active={tab === item[0]} type="button" role="tab" aria-selected={tab === item[0]} onclick={() => (tab = item[0] as typeof tab)}>{item[1]}</button>{/each}</div>
  {#if tab === 'overview'}<ActiveStreamsChart snapshot={monitorState.snapshot} onInspect={inspectRequest} /><section class="monitor-card overview-requests"><header class="card-heading"><div><h3>Active requests <span class="count">{monitorState.snapshot?.metrics.activeRequests ?? 0}</span></h3><p>Current gateway activity</p></div></header>{#if requests.length}<div class="compact-list">{#each requests.slice(0, 8) as request}<button type="button" onclick={() => inspectRequest(request.id)}><strong>#{request.id} {request.model ?? 'Unknown'}</strong><span>{request.provider ?? 'Unknown'} · {request.status}</span></button>{/each}</div>{:else}<div class="empty-state">No active requests. Activity will appear here as traffic arrives.</div>{/if}</section><div class="metric-grid">{#each [['Median TTFT', monitorState.snapshot?.metrics.medianTtftMs === null ? 'Unknown' : `${monitorState.snapshot?.metrics.medianTtftMs ?? 'Unknown'} ms`], ['Output rate', monitorState.snapshot?.metrics.outputTokensPerSecond ?? 'Unknown'], ['Queue depth', monitorState.snapshot?.metrics.queueDepth ?? 'Unknown'], ['Retries', monitorState.snapshot?.metrics.retries ?? 'Unknown'], ['Fallbacks', monitorState.snapshot?.metrics.fallbacks ?? 0], ['Provider health', monitorState.snapshot?.metrics.providerHealth ?? 'Unknown'], ['Rate limit', monitorState.snapshot?.metrics.rateLimitPercent === null ? 'Unknown' : `${monitorState.snapshot?.metrics.rateLimitPercent ?? 'Unknown'}%`]] as metric}<article class="monitor-card metric"><span>{metric[0]}</span><strong>{metric[1]}</strong></article>{/each}</div>{:else if tab === 'inspector'}<LiveInspectorPanel requests={requests} initialRequestId={inspectedRequestId} />{:else}<SystemHealthPanel health={monitorState.snapshot?.health ?? null} />{/if}
</div>
