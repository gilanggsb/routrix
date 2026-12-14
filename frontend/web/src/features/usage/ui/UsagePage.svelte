<script lang="ts">
  import { onMount } from 'svelte';
  import { Activity, FileText } from '@lucide/svelte';
  import { formatApiError, type RequestDetailItem, type UsageBreakdownResponse, type UsageHistoryItem, type UsageStatsResponse } from '../../../lib/api-client';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { clampUsagePage } from '../logic/usage';
  import type { RecentRequestSnapshot, TopologyProviderInput, UsageLiveSnapshot } from '../logic/topology';
  import {
    fetchTopologyProviders,
    fetchUsageBreakdown,
    fetchUsageDetails,
    fetchUsageDetailsOptions,
    fetchUsageHistory,
    fetchUsageSummary,
    subscribeUsageStream,
    type UsageDetailsFilters,
    type UsageHistoryPagination,
    type UsagePeriod
  } from '../services/usage-api';
  import UsageStatsCards from './UsageStatsCards.svelte';
  import ProviderTopology from './ProviderTopology.svelte';
  import RecentRequestsFeed from './RecentRequestsFeed.svelte';
  import DailyUsageChart from './DailyUsageChart.svelte';
  import UsageHistoryTable from './UsageHistoryTable.svelte';
  import RequestDetailsPanel from './RequestDetailsPanel.svelte';
  import UsageBreakdown from './UsageBreakdown.svelte';
  import './UsagePage.css';

  const PERIOD_OPTIONS: Array<{ value: UsagePeriod; label: string }> = [
    { value: 'today', label: 'Today' },
    { value: '24h', label: '24h' },
    { value: '7d', label: '7D' },
    { value: '30d', label: '30D' },
    { value: '60d', label: '60D' },
    { value: 'all', label: 'All' }
  ];

  let activeTab: 'overview' | 'details' = $state('overview');
  let stats = $state<UsageStatsResponse | null>(null);
  let history: UsageHistoryItem[] = $state([]);
  let pagination: UsageHistoryPagination | null = $state(null);
  let details: RequestDetailItem[] = $state([]);
  let detailsPagination: UsageHistoryPagination | null = $state(null);
  let detailFilters: UsageDetailsFilters = $state({});
  let detailOptions = $state<{ providers: string[]; models: string[] }>({ providers: [], models: [] });
  let optionsLoading = $state(true);
  let optionsError = $state('');
  let optionsRequest = 0;
  let breakdown: UsageBreakdownResponse | null = $state(null);
  let topologyProviders: TopologyProviderInput[] = $state([]);
  let topologyLoading = $state(true);
  let liveSnapshot = $state<UsageLiveSnapshot | null>(null);
  let period: UsagePeriod = $state('all');
  let page = $state(1);
  let statsLoading = $state(true);
  let historyLoading = $state(true);
  let detailsLoading = $state(true);
  let breakdownLoading = $state(true);
  let statsError = $state('');
  let historyError = $state('');
  let detailsError = $state('');
  let breakdownError = $state('');
  let ui = $state(createActionState());
  let statsRequest = 0;
  let historyRequest = 0;
  let detailsRequest = 0;
  let breakdownRequest = 0;

  let recentFeed = $derived<RecentRequestSnapshot[]>(
    liveSnapshot?.recentRequests
      ?? (stats?.history ?? []).slice(0, 20).map((item) => ({
        timestamp: item.timestamp,
        provider: item.provider,
        model: item.model,
        requestedModel: item.requestedModel ?? null,
        promptTokens: item.promptTokens,
        completionTokens: item.completionTokens,
        cachedTokens: item.cachedTokens ?? 0,
        status: 200
      }))
  );

  async function refreshTopology() {
    topologyLoading = true;
    try {
      topologyProviders = await fetchTopologyProviders();
    } finally {
      topologyLoading = false;
    }
  }

  async function refreshBreakdown(selected: UsagePeriod) {
    const request = ++breakdownRequest;
    breakdownLoading = true;
    breakdownError = '';
    const res = await fetchUsageBreakdown(selected);
    if (request !== breakdownRequest) return;
    breakdown = res.ok ? res.data : null;
    breakdownError = res.ok ? '' : `Usage breakdown: ${formatApiError(res)}`;
    breakdownLoading = false;
  }

  async function refreshStats(selected: UsagePeriod) {
    const request = ++statsRequest;
    statsLoading = true;
    statsError = '';
    const res = await fetchUsageSummary(selected);
    if (request !== statsRequest) return;
    statsLoading = false;
    stats = res.ok ? res.data : null;
    statsError = res.ok ? '' : `Usage summary: ${formatApiError(res)}`;
  }

  async function refreshHistory(selected: UsagePeriod, selectedPage: number) {
    const request = ++historyRequest;
    historyLoading = true;
    historyError = '';
    const res = await fetchUsageHistory(selected, selectedPage);
    if (request !== historyRequest) return;
    if (!res.ok) {
      history = [];
      pagination = null;
      historyError = `Usage history: ${formatApiError(res)}`;
      historyLoading = false;
      return;
    }
    const boundedPage = clampUsagePage(res.data.pagination.page, res.data.pagination.totalPages);
    if (boundedPage !== selectedPage) {
      page = boundedPage;
      await refreshHistory(selected, boundedPage);
      return;
    }
    history = res.data.history;
    pagination = res.data.pagination;
    historyLoading = false;
  }

  async function refreshDetailOptions() {
    const request = ++optionsRequest;
    optionsLoading = true;
    optionsError = '';
    const res = await fetchUsageDetailsOptions();
    if (request !== optionsRequest) return;
    detailOptions = res.ok ? res.data : { providers: [], models: [] };
    optionsError = res.ok ? '' : `Request detail filters: ${formatApiError(res)}`;
    optionsLoading = false;
  }

  async function refreshDetails(selectedFilters = detailFilters, selectedPage = detailsPagination?.page ?? 1) {
    const request = ++detailsRequest;
    detailsLoading = true;
    detailsError = '';
    const res = await fetchUsageDetails(selectedFilters, selectedPage);
    if (request !== detailsRequest) return;
    details = res.ok ? res.data.details : [];
    detailsPagination = res.ok ? res.data.pagination : null;
    detailsError = res.ok ? '' : `Request details: ${formatApiError(res)}`;
    detailsLoading = false;
  }

  function changeDetailFilters(filters: UsageDetailsFilters) {
    detailFilters = filters;
    void refreshDetails(filters, 1);
  }

  function changeDetailPage(next: number) {
    if (!detailsPagination || next < 1 || next > detailsPagination.totalPages || detailsLoading) return;
    void refreshDetails(detailFilters, next);
  }

  async function refresh() {
    await Promise.all([
      refreshStats(period),
      refreshHistory(period, page),
      refreshBreakdown(period),
      refreshDetails(),
      refreshDetailOptions(),
      refreshTopology()
    ]);
  }

  function selectPeriod(next: UsagePeriod) {
    if (next === period) return;
    period = next;
    page = 1;
    void refreshStats(period);
    void refreshHistory(period, page);
    void refreshBreakdown(period);
  }

  function changePage(next: number) {
    if (!pagination || next < 1 || next > pagination.totalPages || historyLoading) return;
    page = next;
    void refreshHistory(period, page);
  }

  onMount(() => {
    void refresh();
    return subscribeUsageStream((snapshot) => {
      liveSnapshot = snapshot;
    });
  });
</script>

<div class="usage-page">
  <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />
  {#each [statsError, historyError, breakdownError] as error}
    {#if error}<div class="rx-banner error" role="alert">{error}</div>{/if}
  {/each}

  <div class="usage-toolbar">
    <div class="usage-segmented" role="tablist" aria-label="Usage views">
      <button
        type="button"
        role="tab"
        aria-selected={activeTab === 'overview'}
        class="usage-seg-btn"
        class:active={activeTab === 'overview'}
        onclick={() => { activeTab = 'overview'; }}
      >
        <Activity size={15} />
        <span>Overview</span>
      </button>
      <button
        type="button"
        role="tab"
        aria-selected={activeTab === 'details'}
        class="usage-seg-btn"
        class:active={activeTab === 'details'}
        onclick={() => { activeTab = 'details'; }}
      >
        <FileText size={15} />
        <span>Details</span>
        {#if detailsPagination}
          <span class="usage-tab-badge">{detailsPagination.total}</span>
        {/if}
      </button>
    </div>

    <div class="usage-segmented small" role="group" aria-label="Usage period">
      {#each PERIOD_OPTIONS as opt}
        <button
          type="button"
          aria-pressed={period === opt.value}
          class="usage-seg-btn"
          class:active={period === opt.value}
          onclick={() => selectPeriod(opt.value)}
        >
          {opt.label}
        </button>
      {/each}
    </div>
  </div>

  {#if activeTab === 'overview'}
    <UsageStatsCards {stats} loading={statsLoading} />
    <div class="usage-live-grid">
      <ProviderTopology
        providers={topologyProviders}
        activeRequests={liveSnapshot?.activeRequests ?? []}
        lastProvider={liveSnapshot?.lastProvider ?? null}
        errorProvider={liveSnapshot?.errorProvider ?? null}
        loading={topologyLoading}
      />
      <RecentRequestsFeed requests={recentFeed} loading={statsLoading && !liveSnapshot} />
    </div>
    <DailyUsageChart {stats} loading={statsLoading} {period} />
    <UsageBreakdown {breakdown} loading={breakdownLoading} error={breakdownError} />
  {:else}
    <RequestDetailsPanel
      {details}
      filters={detailFilters}
      providerOptions={detailOptions.providers}
      modelOptions={detailOptions.models}
      optionsLoading={optionsLoading}
      optionsError={optionsError}
      pagination={detailsPagination}
      loading={detailsLoading}
      error={detailsError}
      onfilter={changeDetailFilters}
      onpage={changeDetailPage}
      onrefresh={() => void refreshDetails(detailFilters, detailsPagination?.page ?? 1)}
      onoptionsrefresh={() => void refreshDetailOptions()}
    />
    <UsageHistoryTable
      {history}
      {pagination}
      loading={historyLoading}
      error={historyError}
      onpage={changePage}
      onrefresh={() => void refresh()}
    />
  {/if}
</div>
