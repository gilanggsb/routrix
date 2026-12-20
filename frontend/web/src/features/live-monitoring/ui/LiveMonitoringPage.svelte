<script lang="ts">
  import { onMount } from 'svelte';
  import { MonitoringState } from '../state/monitoring.svelte.ts';
  import ActiveStreamsChart from './ActiveStreamsChart.svelte';
  import OverviewRequestsCard from './OverviewRequestsCard.svelte';
  import OverviewMetricsGrid from './OverviewMetricsGrid.svelte';
  import LiveInspectorPanel from './LiveInspectorPanel.svelte';
  import SystemHealthPanel from './SystemHealthPanel.svelte';
  import './LiveMonitoringPage.css';
  import './LiveInspector.css';
  import './SystemHealth.css';

  type MonitoringTab = 'overview' | 'inspector' | 'health';

  const monitorState = new MonitoringState();
  let tab = $state<MonitoringTab>('overview');
  let inspectedRequestId = $state<number | null>(null);
  const requests = $derived([
    ...(monitorState.snapshot?.activeRequests ?? []),
    ...(monitorState.snapshot?.recentRequests ?? [])
  ]);

  const TABS: Array<{ id: MonitoringTab; label: string }> = [
    { id: 'overview', label: 'Overview' },
    { id: 'inspector', label: 'Live Inspector' },
    { id: 'health', label: 'System Health' }
  ];

  onMount(() => monitorState.mount());

  function inspectRequest(requestId: number | null) {
    inspectedRequestId = requestId;
    tab = 'inspector';
  }
</script>

<div class="monitor-page">
  <div class="monitor-intro">
    <div class="monitor-intro-copy">
      <p class="monitor-eyebrow">
        OBSERVABILITY <span class="monitor-eyebrow-line" aria-hidden="true"></span> LIVE STREAM
      </p>
    </div>
    <div class="monitor-actions">
      <span class={`stream-status ${monitorState.status}`} role="status">
        <span class="status-dot" aria-hidden="true"></span>
        {monitorState.status}
      </span>
      <button class="rx-btn secondary" type="button" aria-pressed={monitorState.paused} onclick={monitorState.togglePause}>
        {monitorState.paused ? 'Resume updates' : 'Pause updates'}
      </button>
    </div>
  </div>

  {#if monitorState.error}
    <div class="monitor-alert" role="alert">{monitorState.error} Updates will resume after reconnect.</div>
  {/if}

  <div class="monitor-tabs" role="tablist" aria-label="Monitoring views">
    {#each TABS as item}
      <button
        id={`tab-${item.id}`}
        class:active={tab === item.id}
        type="button"
        role="tab"
        aria-selected={tab === item.id}
        onclick={() => (tab = item.id)}
      >
        {item.label}
      </button>
    {/each}
  </div>

  {#if tab === 'overview'}
    <div class="overview-stack">
      <ActiveStreamsChart snapshot={monitorState.snapshot} onInspect={inspectRequest} />
      <OverviewRequestsCard
        requests={requests}
        activeCount={monitorState.snapshot?.metrics.activeRequests ?? 0}
        onInspect={inspectRequest}
      />
      <OverviewMetricsGrid metrics={monitorState.snapshot?.metrics ?? null} />
    </div>
  {:else if tab === 'inspector'}
    <LiveInspectorPanel requests={requests} initialRequestId={inspectedRequestId} />
  {:else}
    <SystemHealthPanel health={monitorState.snapshot?.health ?? null} />
  {/if}
</div>
