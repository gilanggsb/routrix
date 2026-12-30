<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { onDestroy, onMount, tick } from 'svelte';
  import { page } from '$app/state';
  import { Activity, FileText } from '@lucide/svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import SuccessToast from '../../dashboard/ui/SuccessToast.svelte';
  import { USAGE_PERIOD_OPTIONS, UsageState } from '../state/usage-state.svelte';
  import ChatUsageAccessCard from './ChatUsageAccessCard.svelte';
  import UsageStatsCards from './UsageStatsCards.svelte';
  import ProviderTopology from './ProviderTopology.svelte';
  import RecentRequestsFeed from './RecentRequestsFeed.svelte';
  import DailyUsageChart from './DailyUsageChart.svelte';
  import UsageHistoryTable from './UsageHistoryTable.svelte';
  import RequestDetailsPanel from './RequestDetailsPanel.svelte';
  import UsageBreakdown from './UsageBreakdown.svelte';
  import './UsagePage.css';

  const usageState = new UsageState();
  let target = $derived(page.url.searchParams.get('target'));
  let breakdownTarget = $derived(page.url.searchParams.get('tab') === 'breakdown' && target === 'models');
  let focusedTarget = $state('');
  let detailsView = $state<'requests' | 'history'>('requests');
  let highlightGeneration = 0;
  let highlightTimer: number | undefined;
  let navigationKey = $derived(`${page.url.pathname}?${page.url.searchParams.toString()}`);
  let focusedNavigationKey = $state('');

  function nextFrame(signal: AbortSignal): Promise<boolean> {
    return new Promise((resolve) => {
      if (signal.aborted) {
        resolve(false);
        return;
      }
      const frame = requestAnimationFrame(() => {
        signal.removeEventListener('abort', cancel);
        resolve(!signal.aborted);
      });
      const cancel = () => {
        cancelAnimationFrame(frame);
        signal.removeEventListener('abort', cancel);
        resolve(false);
      };
      signal.addEventListener('abort', cancel, { once: true });
    });
  }

  async function focusTarget(id: string, signal: AbortSignal): Promise<boolean> {
    const element = document.getElementById(id);
    if (!element || signal.aborted) return false;
    const reducedMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    let stableFrames = 0;
    let previousHeight = element.getBoundingClientRect().height;
    while (stableFrames < 4) {
      if (!await nextFrame(signal)) return false;
      if (signal.aborted) return false;
      const currentHeight = element.getBoundingClientRect().height;
      stableFrames = Math.abs(currentHeight - previousHeight) < 0.5 ? stableFrames + 1 : 0;
      previousHeight = currentHeight;
    }
    if (signal.aborted || !document.getElementById(id)) return false;
    element.scrollIntoView({ block: 'start', behavior: reducedMotion ? 'auto' : 'smooth' });
    if (!await nextFrame(signal) || !await nextFrame(signal)) return false;
    if (signal.aborted) return false;
    const focusable = element.querySelector<HTMLElement>('[tabindex], h2, h3') ?? element;
    if (!focusable.hasAttribute('tabindex')) focusable.setAttribute('tabindex', '-1');
    if (signal.aborted) return false;
    focusable.focus({ preventScroll: true });
    if (signal.aborted) return false;
    const generation = ++highlightGeneration;
    if (highlightTimer !== undefined) window.clearTimeout(highlightTimer);
    focusedTarget = id;
    highlightTimer = window.setTimeout(() => {
      if (generation === highlightGeneration) {
        focusedTarget = '';
        highlightTimer = undefined;
      }
    }, 900);
    return true;
  }

  $effect(() => {
    const requested = page.url.searchParams.get('tab') === 'details' ? 'request-details' :
      page.url.searchParams.get('tab') === 'breakdown' && page.url.searchParams.get('target') === 'models' ? 'usage-breakdown' :
      page.url.searchParams.get('target') === 'chart' ? 'usage-chart' : '';
    const key = navigationKey;
    if (!requested || focusedNavigationKey === key) return;
    const controller = new AbortController();
    const { signal } = controller;
    const observer = new MutationObserver(() => {
      if (signal.aborted || !document.getElementById(requested)) return;
      observer.disconnect();
      void tick().then(async () => {
        if (signal.aborted) return;
        const focused = await focusTarget(requested, signal);
        if (focused && !signal.aborted) focusedNavigationKey = key;
      });
    });
    observer.observe(document.body, { childList: true, subtree: true });
    void tick().then(async () => {
      if (signal.aborted || !document.getElementById(requested)) return;
      observer.disconnect();
      const focused = await focusTarget(requested, signal);
      if (focused && !signal.aborted) focusedNavigationKey = key;
    });
    return () => {
      controller.abort();
      observer.disconnect();
      if (navigationKey !== key) {
        if (highlightTimer !== undefined) window.clearTimeout(highlightTimer);
        highlightTimer = undefined;
        focusedTarget = '';
      }
    };
  });

  onMount(() => {
    if (page.url.searchParams.get('tab') === 'details') usageState.activeTab = 'details';
    return usageState.mount();
  });

  onDestroy(() => {
    if (highlightTimer !== undefined) window.clearTimeout(highlightTimer);
    highlightTimer = undefined;
    focusedTarget = '';
  });
</script>

<div class="usage-page">
  <StatusBanner errorMsg={usageState.ui.errorMsg} />
  <SuccessToast message={usageState.ui.notice} ondismiss={() => (usageState.ui.notice = '')} />
  {#each [usageState.statsError, usageState.historyError, usageState.breakdownError] as error}
    {#if error}<div class="rx-banner error" role="alert">{error}</div>{/if}
  {/each}

  <div class="usage-toolbar">
    <div class="usage-segmented" role="tablist" aria-label="Usage views">
      <Button
        unstyled
        type="button"
        role="tab"
        aria-selected={usageState.activeTab === 'overview'}
        class={`usage-seg-btn${usageState.activeTab === 'overview' ? ' active' : ''}`}
        onclick={() => { usageState.activeTab = 'overview'; }}
      >
        <Activity size={15} />
        <span>Overview</span>
      </Button>
      <Button
        unstyled
        type="button"
        role="tab"
        aria-selected={usageState.activeTab === 'details'}
        class={`usage-seg-btn${usageState.activeTab === 'details' ? ' active' : ''}`}
        onclick={() => { usageState.activeTab = 'details'; }}
      >
        <FileText size={15} />
        <span>Details</span>
        {#if usageState.detailsPagination}
          <span class="usage-tab-badge">{usageState.detailsPagination.total}</span>
        {/if}
      </Button>
    </div>

    <div class="usage-segmented small" role="group" aria-label="Usage period">
      {#each USAGE_PERIOD_OPTIONS as opt}
        <Button
          unstyled
          type="button"
          aria-pressed={usageState.period === opt.value}
          class={`usage-seg-btn${usageState.period === opt.value ? ' active' : ''}`}
          onclick={() => usageState.selectPeriod(opt.value)}
        >
          {opt.label}
        </Button>
      {/each}
    </div>
  </div>

  {#if usageState.activeTab === 'overview'}
    <UsageStatsCards stats={usageState.stats} loading={usageState.statsLoading} />
    <div class="usage-live-grid">
      <ProviderTopology
        providers={usageState.topologyProviders}
        activeRequests={usageState.liveSnapshot?.activeRequests ?? []}
        lastProvider={usageState.liveSnapshot?.lastProvider ?? null}
        errorProvider={usageState.liveSnapshot?.errorProvider ?? null}
        loading={usageState.topologyLoading}
      />
      <RecentRequestsFeed
        requests={usageState.recentFeed}
        loading={usageState.statsLoading && !usageState.liveSnapshot}
      />
    </div>
    <div id="usage-chart" class:usage-target-highlight={focusedTarget === 'usage-chart'}>
      <DailyUsageChart stats={usageState.stats} loading={usageState.statsLoading} period={usageState.period} />
    </div>
    <div id="usage-breakdown" class:usage-target-highlight={focusedTarget === 'usage-breakdown'}>
    <UsageBreakdown
      breakdown={usageState.breakdown}
      loading={usageState.breakdownLoading}
      error={usageState.breakdownError}
      initialDimension={breakdownTarget ? 'models' : undefined}
    />
    </div>
    <ChatUsageAccessCard
      enabled={usageState.chatUsage.enabled}
      loading={usageState.chatUsage.loading}
      busy={usageState.chatUsage.ui.pending.length > 0}
      loadError={usageState.chatUsage.loadError}
      errorMsg={usageState.chatUsage.ui.errorMsg}
      notice={usageState.chatUsage.ui.notice}
      onsave={usageState.saveChatUsageAccess}
    />
  {:else}
    <div class="usage-segmented small usage-details-views" role="group" aria-label="Details table">
      <Button unstyled class={detailsView === 'requests' ? 'usage-seg-btn active' : 'usage-seg-btn'} aria-pressed={detailsView === 'requests'} onclick={() => (detailsView = 'requests')}>Request details</Button>
      <Button unstyled class={detailsView === 'history' ? 'usage-seg-btn active' : 'usage-seg-btn'} aria-pressed={detailsView === 'history'} onclick={() => (detailsView = 'history')}>Usage history</Button>
    </div>
    {#if detailsView === 'requests'}
      <div id="request-details" class:usage-target-highlight={focusedTarget === 'request-details'}>
        <RequestDetailsPanel
          details={usageState.details}
          filters={usageState.detailFilters}
          providerOptions={usageState.detailOptions.providers}
          modelOptions={usageState.detailOptions.models}
          optionsLoading={usageState.optionsLoading}
          optionsError={usageState.optionsError}
          pagination={usageState.detailsPagination}
          loading={usageState.detailsLoading}
          error={usageState.detailsError}
          onfilter={usageState.changeDetailFilters}
          onpage={usageState.changeDetailPage}
          onrefresh={() =>
            void usageState.refreshDetails(usageState.detailFilters, usageState.detailsPagination?.page ?? 1)}
          onoptionsrefresh={() => void usageState.refreshDetailOptions()}
        />
      </div>
    {:else}
      <UsageHistoryTable
        history={usageState.history}
        pagination={usageState.pagination}
        loading={usageState.historyLoading}
        error={usageState.historyError}
        onpage={usageState.changePage}
        onrefresh={() => void usageState.refresh()}
      />
    {/if}
  {/if}
</div>
