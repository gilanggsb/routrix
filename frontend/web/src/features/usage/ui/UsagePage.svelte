<script lang="ts">
  import { onMount } from 'svelte';
  import { formatApiError, type RequestDetailItem, type UsageBreakdownResponse, type UsageHistoryItem, type UsageStatsResponse } from '../../../lib/api-client';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { clampUsagePage, resetPricingAction, savePricingAction } from '../logic/usage';
  import { fetchPricing, fetchUsageBreakdown, fetchUsageDetails, fetchUsageDetailsOptions, fetchUsageHistory, fetchUsageSummary, type PricingSnapshot, type UsageDetailsFilters, type UsageHistoryPagination, type UsagePeriod } from '../services/usage-api';
  import UsageStatsCards from './UsageStatsCards.svelte';
  import DailyUsageChart from './DailyUsageChart.svelte';
  import PricingRatesCard from './PricingRatesCard.svelte';
  import UsageHistoryTable from './UsageHistoryTable.svelte';
  import RequestDetailsPanel from './RequestDetailsPanel.svelte';
  import UsageBreakdown from './UsageBreakdown.svelte';
  import './UsagePage.css';

  let stats: UsageStatsResponse | null = $state(null);
  let history: UsageHistoryItem[] = $state([]);
  let pagination: UsageHistoryPagination | null = $state(null);
  let details: RequestDetailItem[] = $state([]);
  let detailsPagination: UsageHistoryPagination | null = $state(null);
  let detailFilters: UsageDetailsFilters = $state({});
  let detailOptions = $state<{ providers: string[]; models: string[] }>({ providers: [], models: [] });
  let optionsLoading = $state(true);
  let optionsError = $state('');
  let optionsRequest = 0;
  let pricing: PricingSnapshot = $state({ rates: {}, overrides: {} });
  let breakdown: UsageBreakdownResponse | null = $state(null);
  let period: UsagePeriod = $state('all');
  let page = $state(1);
  let statsLoading = $state(true);
  let historyLoading = $state(true);
  let detailsLoading = $state(true);
  let pricingLoading = $state(true);
  let breakdownLoading = $state(true);
  let statsError = $state('');
  let historyError = $state('');
  let detailsError = $state('');
  let pricingError = $state('');
  let breakdownError = $state('');
  let ui = $state(createActionState());
  let statsRequest = 0;
  let historyRequest = 0;
  let detailsRequest = 0;
  let pricingRequest = 0;
  let breakdownRequest = 0;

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

  async function refreshPricing() {
    const request = ++pricingRequest;
    pricingLoading = true;
    pricingError = '';
    const res = await fetchPricing();
    if (request !== pricingRequest) return;
    pricing = res.ok ? res.data : { rates: {}, overrides: {} };
    pricingError = res.ok ? '' : `Pricing: ${formatApiError(res)}`;
    pricingLoading = false;
  }

  async function refresh() {
    await Promise.all([refreshStats(period), refreshHistory(period, page), refreshBreakdown(period), refreshDetails(), refreshDetailOptions(), refreshPricing()]);
  }

  function changePeriod(event: Event) {
    period = (event.currentTarget as HTMLSelectElement).value as UsagePeriod;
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

  onMount(() => { void refresh(); });

  async function handleSaveRate(model: string, rate: { input: number; output: number }) {
    const res = await savePricingAction(ui, model, rate, refresh);
    return res.ok;
  }

  async function handleResetRate(model: string) {
    await resetPricingAction(ui, model, refresh);
  }
</script>

<div class="usage-page">
  <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />
  {#each [statsError, historyError, pricingError, breakdownError] as error}
    {#if error}<div class="rx-banner error" role="alert">{error}</div>{/if}
  {/each}
  <div class="usage-period">
    <label for="usage-period">Usage period</label>
    <select id="usage-period" value={period} onchange={changePeriod}>
      <option value="all">All</option>
      <option value="today">Today (UTC)</option>
      <option value="24h">Last 24 hours</option>
      <option value="7d">Last 7 days</option>
      <option value="30d">Last 30 days</option>
      <option value="60d">Last 60 days</option>
    </select>
  </div>
  <UsageStatsCards {stats} loading={statsLoading} />
  <DailyUsageChart {stats} loading={statsLoading} {period} />
  <UsageBreakdown {breakdown} loading={breakdownLoading} error={breakdownError} />
  <PricingRatesCard {pricing} loading={pricingLoading} busy={ui.busy} onsaveRate={handleSaveRate} onresetRate={handleResetRate} />
  <UsageHistoryTable {history} {pagination} loading={historyLoading} error={historyError} onpage={changePage} onrefresh={() => void refresh()} />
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
</div>
