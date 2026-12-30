<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { onMount } from 'svelte';
  import { RefreshCw } from '@lucide/svelte';
  import { MonitoringState } from '../state/monitoring.svelte.ts';
  import { newestFirst } from '../logic/monitoring-pure.ts';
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
  const requests = $derived(newestFirst(monitorState.snapshot));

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
    </div>
  </div>

  {#if monitorState.error}
    <div class="monitor-alert" role="alert">{monitorState.error} Updates will resume after reconnect.</div>
  {/if}

  <div class="monitor-tabs-row">
    <div class="monitor-tabs" role="tablist" aria-label="Monitoring views">
      {#each TABS as item}
        <Button
          unstyled
          class={tab === item.id ? 'active' : ''}
          id={`tab-${item.id}`}
          type="button"
          role="tab"
          aria-selected={tab === item.id}
          onclick={() => (tab = item.id)}
        >
          {item.label}
        </Button>
      {/each}
    </div>
    <Button
      unstyled
      type="button"
      class="stream-refresh-btn"
      aria-label={monitorState.status === 'reconnecting' || monitorState.status === 'paused' ? 'Reconnect stream' : 'Refresh stream'}
      title={monitorState.status === 'reconnecting' || monitorState.status === 'paused' ? 'Reconnect stream' : 'Refresh stream'}
      disabled={monitorState.status === 'connecting' || monitorState.status === 'denied'}
      onclick={() => monitorState.refresh()}
    >
      <RefreshCw
        size={16}
        aria-hidden="true"
        class={monitorState.status === 'connecting' ? 'spin-icon' : ''}
      />
    </Button>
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
