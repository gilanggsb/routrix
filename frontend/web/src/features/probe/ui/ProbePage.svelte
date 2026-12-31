<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import Button from '../../dashboard/components/Button.svelte';
  import DashboardShell from '../../dashboard/components/DashboardShell.svelte';
  import { APP_ROUTES } from '../../../lib/routes';
  import { parseProbeTab, probeTabQuery, type ProbeTab } from '../logic/probe-pure';
  import { ProbeState } from '../state/probe-state.svelte';
  import ProbeHistoryPanel from './ProbeHistoryPanel.svelte';
  import ProbeRunPanel from './ProbeRunPanel.svelte';
  import './ProbePage.css';

  const probe = new ProbeState();
  let activeTab = $derived(parseProbeTab(page.url.search));

  onMount(() => probe.mount());

  $effect(() => {
    if (activeTab === 'history' && probe.featureEnabled && !probe.historyPage && !probe.historyLoading) {
      void probe.loadHistory(true);
    }
  });

  function switchTab(next: ProbeTab) {
    void goto(`${APP_ROUTES.probe}${probeTabQuery(next)}`, {
      replaceState: false
    });
    if (next === 'history' && probe.featureEnabled) {
      void probe.loadHistory(true);
    }
  }
</script>

<svelte:head>
  <title>Probe Model · Routrix</title>
</svelte:head>

<DashboardShell
  title="Probe Model"
  subtitle="Verify the real model behind a provider, gateway model/combo, or custom endpoint."
>
  {#snippet children(_session)}
    <div class="probe-page">
      {#if !probe.featureEnabled}
        <section class="rx-card" data-testid="probe-disabled-card">
          <h2 style="margin-top: 0;">Probe Model is disabled</h2>
          <p class="rx-muted">
            Enable Probe Model in Settings &rarr; Data &amp; Sync to run model verification probes
            and view probe history.
          </p>
          <a class="rx-btn primary" href={`${APP_ROUTES.settings}?tab=data`}>
            Open Settings (Data &amp; Sync)
          </a>
        </section>
      {:else}
        <div class="probe-tabs" role="tablist" aria-label="Probe Model views">
          <Button
            unstyled
            type="button"
            role="tab"
            aria-selected={activeTab === 'run'}
            class={`probe-tab-btn${activeTab === 'run' ? ' is-active' : ''}`}
            onclick={() => switchTab('run')}
            data-testid="probe-tab-run"
          >
            Run Probe
          </Button>
          <Button
            unstyled
            type="button"
            role="tab"
            aria-selected={activeTab === 'history'}
            class={`probe-tab-btn${activeTab === 'history' ? ' is-active' : ''}`}
            onclick={() => switchTab('history')}
            data-testid="probe-tab-history"
          >
            <span>History</span>
            {#if probe.historyPage}
              <span class="probe-tab-count">{probe.historyPage.total}</span>
            {/if}
          </Button>
        </div>

        {#if activeTab === 'run'}
          <ProbeRunPanel state={probe} onopenhistory={() => switchTab('history')} />
        {:else}
          <ProbeHistoryPanel state={probe} />
        {/if}
      {/if}
    </div>
  {/snippet}
</DashboardShell>
