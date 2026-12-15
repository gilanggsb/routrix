<script lang="ts">
  import { onMount } from 'svelte';
  import { Activity, FileText } from '@lucide/svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { USAGE_PERIOD_OPTIONS, UsageState } from '../state/usage-state.svelte';
  import UsageStatsCards from './UsageStatsCards.svelte';
  import ProviderTopology from './ProviderTopology.svelte';
  import RecentRequestsFeed from './RecentRequestsFeed.svelte';
  import DailyUsageChart from './DailyUsageChart.svelte';
  import UsageHistoryTable from './UsageHistoryTable.svelte';
  import RequestDetailsPanel from './RequestDetailsPanel.svelte';
  import UsageBreakdown from './UsageBreakdown.svelte';
  import './UsagePage.css';

  const state = new UsageState();

  onMount(() => state.mount());
</script>

<div class="usage-page">
  <StatusBanner errorMsg={state.ui.errorMsg} notice={state.ui.notice} />
  {#each [state.statsError, state.historyError, state.breakdownError] as error}
    {#if error}<div class="rx-banner error" role="alert">{error}</div>{/if}
  {/each}

  <div class="usage-toolbar">
    <div class="usage-segmented" role="tablist" aria-label="Usage views">
      <button
        type="button"
        role="tab"
        aria-selected={state.activeTab === 'overview'}
        class="usage-seg-btn"
        class:active={state.activeTab === 'overview'}
        onclick={() => { state.activeTab = 'overview'; }}
      >
        <Activity size={15} />
        <span>Overview</span>
      </button>
      <button
        type="button"
        role="tab"
        aria-selected={state.activeTab === 'details'}
        class="usage-seg-btn"
        class:active={state.activeTab === 'details'}
        onclick={() => { state.activeTab = 'details'; }}
      >
        <FileText size={15} />
        <span>Details</span>
        {#if state.detailsPagination}
          <span class="usage-tab-badge">{state.detailsPagination.total}</span>
        {/if}
      </button>
    </div>

    <div class="usage-segmented small" role="group" aria-label="Usage period">
      {#each USAGE_PERIOD_OPTIONS as opt}
        <button
          type="button"
          aria-pressed={state.period === opt.value}
          class="usage-seg-btn"
          class:active={state.period === opt.value}
          onclick={() => state.selectPeriod(opt.value)}
        >
          {opt.label}
        </button>
      {/each}
    </div>
  </div>

  {#if state.activeTab === 'overview'}
    <UsageStatsCards stats={state.stats} loading={state.statsLoading} />
    <div class="usage-live-grid">
      <ProviderTopology
        providers={state.topologyProviders}
        activeRequests={state.liveSnapshot?.activeRequests ?? []}
        lastProvider={state.liveSnapshot?.lastProvider ?? null}
        errorProvider={state.liveSnapshot?.errorProvider ?? null}
        loading={state.topologyLoading}
      />
      <RecentRequestsFeed
        requests={state.recentFeed}
        loading={state.statsLoading && !state.liveSnapshot}
      />
    </div>
    <DailyUsageChart stats={state.stats} loading={state.statsLoading} period={state.period} />
    <UsageBreakdown
      breakdown={state.breakdown}
      loading={state.breakdownLoading}
      error={state.breakdownError}
    />
  {:else}
    <RequestDetailsPanel
      details={state.details}
      filters={state.detailFilters}
      providerOptions={state.detailOptions.providers}
      modelOptions={state.detailOptions.models}
      optionsLoading={state.optionsLoading}
      optionsError={state.optionsError}
      pagination={state.detailsPagination}
      loading={state.detailsLoading}
      error={state.detailsError}
      onfilter={state.changeDetailFilters}
      onpage={state.changeDetailPage}
      onrefresh={() =>
        void state.refreshDetails(state.detailFilters, state.detailsPagination?.page ?? 1)}
      onoptionsrefresh={() => void state.refreshDetailOptions()}
    />
    <UsageHistoryTable
      history={state.history}
      pagination={state.pagination}
      loading={state.historyLoading}
      error={state.historyError}
      onpage={state.changePage}
      onrefresh={() => void state.refresh()}
    />
  {/if}
</div>
