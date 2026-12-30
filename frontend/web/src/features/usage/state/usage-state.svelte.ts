import {
  formatApiError,
  type RequestDetailItem,
  type UsageBreakdownResponse,
  type UsageHistoryItem,
  type UsageStatsResponse
} from '../../../lib/api-client';
import { createActionState } from '../../dashboard/logic/action-runner';
import type {
  RecentRequestSnapshot,
  TopologyProviderInput,
  UsageLiveSnapshot
} from '../logic/topology';
import { clampUsagePage } from '../logic/usage';
import {
  createChatUsageAccessModel,
  loadChatUsageAccessSetting,
  saveChatUsageAccessSetting
} from '../logic/chat-usage-access';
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

export const USAGE_PERIOD_OPTIONS: Array<{ value: UsagePeriod; label: string }> = [
  { value: 'today', label: 'Today' },
  { value: '24h', label: '24h' },
  { value: '7d', label: '7D' },
  { value: '30d', label: '30D' },
  { value: '60d', label: '60D' },
  { value: 'all', label: 'All' }
];

/** Reactive state, request race guards, and live SSE subscription for the Usage dashboard. */
export class UsageState {
  activeTab = $state<'overview' | 'details'>('overview');
  stats = $state<UsageStatsResponse | null>(null);
  history = $state<UsageHistoryItem[]>([]);
  pagination = $state<UsageHistoryPagination | null>(null);
  details = $state<RequestDetailItem[]>([]);
  detailsPagination = $state<UsageHistoryPagination | null>(null);
  detailFilters = $state<UsageDetailsFilters>({});
  detailOptions = $state<{ providers: string[]; models: string[] }>({
    providers: [],
    models: []
  });
  optionsLoading = $state(true);
  optionsError = $state('');
  breakdown = $state<UsageBreakdownResponse | null>(null);
  topologyProviders = $state<TopologyProviderInput[]>([]);
  topologyLoading = $state(true);
  liveSnapshot = $state<UsageLiveSnapshot | null>(null);
  period = $state<UsagePeriod>('all');
  page = $state(1);
  statsLoading = $state(true);
  historyLoading = $state(true);
  detailsLoading = $state(true);
  breakdownLoading = $state(true);
  statsError = $state('');
  historyError = $state('');
  detailsError = $state('');
  breakdownError = $state('');
  ui = $state(createActionState());
  chatUsage = $state(createChatUsageAccessModel());

  private statsRequest = 0;
  private historyRequest = 0;
  private detailsRequest = 0;
  private breakdownRequest = 0;
  private optionsRequest = 0;

  recentFeed = $derived<RecentRequestSnapshot[]>(
    this.liveSnapshot?.recentRequests ??
      (this.stats?.history ?? []).slice(0, 20).map((item) => ({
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

  mount = (): (() => void) => {
    void this.refresh();
    void loadChatUsageAccessSetting(this.chatUsage);
    return subscribeUsageStream((snapshot) => {
      this.liveSnapshot = snapshot;
    });
  };

  saveChatUsageAccess = (enabled: boolean): Promise<boolean> =>
    saveChatUsageAccessSetting(this.chatUsage, enabled);

  refreshTopology = async (): Promise<void> => {
    this.topologyLoading = true;
    try {
      this.topologyProviders = await fetchTopologyProviders();
    } finally {
      this.topologyLoading = false;
    }
  };

  refreshBreakdown = async (selected: UsagePeriod): Promise<void> => {
    const request = ++this.breakdownRequest;
    this.breakdownLoading = true;
    this.breakdownError = '';
    const res = await fetchUsageBreakdown(selected);
    if (request !== this.breakdownRequest) return;
    this.breakdown = res.ok ? res.data : null;
    this.breakdownError = res.ok ? '' : `Usage breakdown: ${formatApiError(res)}`;
    this.breakdownLoading = false;
  };

  refreshStats = async (selected: UsagePeriod): Promise<void> => {
    const request = ++this.statsRequest;
    this.statsLoading = true;
    this.statsError = '';
    const res = await fetchUsageSummary(selected);
    if (request !== this.statsRequest) return;
    this.statsLoading = false;
    this.stats = res.ok ? res.data : null;
    this.statsError = res.ok ? '' : `Usage summary: ${formatApiError(res)}`;
  };

  refreshHistory = async (selected: UsagePeriod, selectedPage: number): Promise<void> => {
    const request = ++this.historyRequest;
    this.historyLoading = true;
    this.historyError = '';
    const res = await fetchUsageHistory(selected, selectedPage);
    if (request !== this.historyRequest) return;
    if (!res.ok) {
      this.history = [];
      this.pagination = null;
      this.historyError = `Usage history: ${formatApiError(res)}`;
      this.historyLoading = false;
      return;
    }
    const boundedPage = clampUsagePage(res.data.pagination.page, res.data.pagination.totalPages);
    if (boundedPage !== selectedPage) {
      this.page = boundedPage;
      await this.refreshHistory(selected, boundedPage);
      return;
    }
    this.history = res.data.history;
    this.pagination = res.data.pagination;
    this.historyLoading = false;
  };

  refreshDetailOptions = async (): Promise<void> => {
    const request = ++this.optionsRequest;
    this.optionsLoading = true;
    this.optionsError = '';
    const res = await fetchUsageDetailsOptions();
    if (request !== this.optionsRequest) return;
    this.detailOptions = res.ok ? res.data : { providers: [], models: [] };
    this.optionsError = res.ok ? '' : `Request detail filters: ${formatApiError(res)}`;
    this.optionsLoading = false;
  };

  refreshDetails = async (
    selectedFilters = this.detailFilters,
    selectedPage = this.detailsPagination?.page ?? 1
  ): Promise<void> => {
    const request = ++this.detailsRequest;
    this.detailsLoading = true;
    this.detailsError = '';
    const res = await fetchUsageDetails(selectedFilters, selectedPage);
    if (request !== this.detailsRequest) return;
    this.details = res.ok ? res.data.details : [];
    this.detailsPagination = res.ok ? res.data.pagination : null;
    this.detailsError = res.ok ? '' : `Request details: ${formatApiError(res)}`;
    this.detailsLoading = false;
  };

  changeDetailFilters = (filters: UsageDetailsFilters): void => {
    this.detailFilters = filters;
    void this.refreshDetails(filters, 1);
  };

  changeDetailPage = (next: number): void => {
    if (!this.detailsPagination || next < 1 || next > this.detailsPagination.totalPages || this.detailsLoading) {
      return;
    }
    void this.refreshDetails(this.detailFilters, next);
  };

  refresh = async (): Promise<void> => {
    await Promise.all([
      this.refreshStats(this.period),
      this.refreshHistory(this.period, this.page),
      this.refreshBreakdown(this.period),
      this.refreshDetails(),
      this.refreshDetailOptions(),
      this.refreshTopology()
    ]);
  };

  selectPeriod = (next: UsagePeriod): void => {
    if (next === this.period) return;
    this.period = next;
    this.page = 1;
    void this.refreshStats(this.period);
    void this.refreshHistory(this.period, this.page);
    void this.refreshBreakdown(this.period);
  };

  changePage = (next: number): void => {
    if (!this.pagination || next < 1 || next > this.pagination.totalPages || this.historyLoading) {
      return;
    }
    this.page = next;
    void this.refreshHistory(this.period, this.page);
  };
}
