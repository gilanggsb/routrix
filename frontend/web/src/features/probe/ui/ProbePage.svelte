<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { Info } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import DashboardShell from '../../dashboard/components/DashboardShell.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import { APP_ROUTES } from '../../../lib/routes';
  import { parseProbeTab, probeTabQuery, type ProbeTab } from '../logic/probe-pure';
  import { ProbeState } from '../state/probe-state.svelte';
  import ProbeHistoryPanel from './ProbeHistoryPanel.svelte';
  import ProbeHowItWorks from './ProbeHowItWorks.svelte';
  import ProbeRunPanel from './ProbeRunPanel.svelte';
  import ProbeSampleDrawer from './ProbeSampleDrawer.svelte';
  import './ProbePage.css';

  const probe = new ProbeState();
  let activeTab = $derived(parseProbeTab(page.url.search));
  let howItWorksOpen = $state(false);

  onMount(() => probe.mount());

  let lastHistoryTab = $state<ProbeTab>('run');
  let historyTabInitialized = $state(false);

  $effect(() => {
    const tab = activeTab;
    if (historyTabInitialized && tab !== lastHistoryTab) {
      lastHistoryTab = tab;
      if (tab === 'history' && probe.featureEnabled && !probe.clearingHistory) {
        void probe.loadHistory(true);
      }
    }
  });

  onMount(() => {
    lastHistoryTab = activeTab;
    historyTabInitialized = true;
    if (activeTab === 'history' && probe.featureEnabled && !probe.historyPage && !probe.historyLoading) {
      void probe.loadHistory(true);
    }
  });

  function switchTab(next: ProbeTab) {
    void goto(`${APP_ROUTES.probe}${probeTabQuery(next)}`, {
      replaceState: false
    });
  }
</script>

<svelte:head>
  <title>Probe Model · Routrix</title>
</svelte:head>

<DashboardShell
  title="Probe Model"
  subtitle="Check that the model you use is really the model it says it is."
>
  {#snippet headerActions()}
    <Button
      icon={Info}
      iconOnly
      label="How it works"
      aria-haspopup="dialog"
      aria-expanded={howItWorksOpen}
      class="probe-info-btn"
      onclick={() => (howItWorksOpen = true)}
      data-testid="probe-how-it-works-btn"
    />
  {/snippet}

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
          <div class="probe-run-content">
            <ProbeRunPanel state={probe} onopenhistory={() => switchTab('history')} />
          </div>
        {:else}
          <ProbeHistoryPanel state={probe} />
        {/if}
      {/if}
    </div>
  {/snippet}
</DashboardShell>

<ModalDialog
  open={howItWorksOpen}
  title="How it works"
  placement="drawer"
  onclose={() => (howItWorksOpen = false)}
>
  <ProbeHowItWorks />
</ModalDialog>

<ProbeSampleDrawer state={probe} />
