import { fetchOverviewMetrics, fetchOverviewUsage, subscribeOverviewStream, type OverviewMetrics, type OverviewRouting } from '../services/overview-api';
import type { OverviewModelDetail, ProviderOverviewItem } from '../logic/overview-live';
import type { UsageLiveSnapshot } from '../../usage/logic/topology';
import type { UsageBreakdownItem, UsageStatsResponse } from '../../../lib/api-client';

/** Reactive state for the dashboard overview summary cards. */
export class OverviewState {
  loading = $state(true);
  errorMsg = $state('');
  metrics = $state<OverviewMetrics>({
    providers: null,
    nodes: null,
    keys: null,
    aliases: null,
    combos: null,
    proxyPools: null,
    totalRequests: null,
    totalTokens: null
  });

  providers = $state<ProviderOverviewItem[] | null>(null);
  routing = $state<OverviewRouting | null>(null);
  gatewayOrigin = $state<string | null>(null);
  providerLabels = $state<Record<string, string>>({});
  streamStatus = $state<'connecting' | 'live' | 'reconnecting' | 'disconnected'>('connecting');
  snapshot = $state<UsageLiveSnapshot | null>(null);

  usageLoading = $state(true);
  today = $state<UsageStatsResponse | null>(null);
  week = $state<UsageStatsResponse | null>(null);
  models = $state<UsageBreakdownItem[] | null>(null);
  modelDetails = $state<OverviewModelDetail[] | null>(null);
  modelsTruncated = $state(false);

  private usageRequest = 0;
  private metricsRequest = 0;
  private refreshTimer: ReturnType<typeof setTimeout> | null = null;
  private lastCompletedKey = '';
  private disposed = false;

  private scheduleUsageRefresh = (): void => {
    if (this.disposed || this.refreshTimer !== null || document.visibilityState !== 'visible') return;
    this.refreshTimer = setTimeout(() => {
      this.refreshTimer = null;
      if (!this.disposed && document.visibilityState === 'visible') void this.loadUsage();
    }, 250);
  };

  connectStream = (): (() => void) => {
    this.disposed = false;
    let streamOpen = false;
    let unsubscribe = () => {};
    const openStream = () => {
      if (this.disposed || streamOpen || document.visibilityState !== 'visible') return;
      streamOpen = true;
      unsubscribe = subscribeOverviewStream(
        (snapshot) => {
          const completedKey = snapshot.recentRequests
            .filter((request) => request.status >= 200)
            .map((request) => `${request.timestamp}|${request.status}|${request.provider}|${request.model}|${request.requestedModel}`)
            .join(';');
          if (this.lastCompletedKey && completedKey !== this.lastCompletedKey) this.scheduleUsageRefresh();
          this.lastCompletedKey = completedKey;
          this.snapshot = snapshot;
          this.streamStatus = 'live';
        },
        () => { this.streamStatus = 'live'; this.scheduleUsageRefresh(); },
        () => { this.streamStatus = 'disconnected'; this.snapshot = null; this.scheduleUsageRefresh(); }
      );
    };
    const closeStream = () => {
      if (!streamOpen) return;
      streamOpen = false;
      unsubscribe();
      unsubscribe = () => {};
    };
    const onVisibility = () => {
      if (document.visibilityState === 'visible') {
        openStream();
        this.scheduleUsageRefresh();
      } else {
        closeStream();
        this.streamStatus = 'reconnecting';
      }
    };
    document.addEventListener('visibilitychange', onVisibility);
    openStream();
    return () => {
      this.disposed = true;
      if (this.refreshTimer !== null) {
        clearTimeout(this.refreshTimer);
        this.refreshTimer = null;
      }
      document.removeEventListener('visibilitychange', onVisibility);
      closeStream();
    };
  };

  loadUsage = async (): Promise<void> => {
    const request = ++this.usageRequest;
    this.usageLoading = true;
    try {
      const result = await fetchOverviewUsage();
      if (this.disposed || request !== this.usageRequest) return;
      this.today = result.today;
      this.week = result.week;
      this.models = result.models;
      this.modelDetails = result.modelDetails;
      this.modelsTruncated = result.modelsTruncated;
    } catch {
      if (!this.disposed && request === this.usageRequest) {
        this.today = null;
        this.week = null;
        this.models = null;
        this.modelDetails = null;
      }
    } finally {
      if (!this.disposed && request === this.usageRequest) this.usageLoading = false;
    }
  };

  load = async (): Promise<void> => {
    const request = ++this.metricsRequest;
    this.loading = true;
    void this.loadUsage();
    try {
      const result = await fetchOverviewMetrics();
      if (this.disposed || request !== this.metricsRequest) return;
      this.metrics = result.metrics;
      this.routing = result.routing;
      this.gatewayOrigin = result.gatewayOrigin;
      this.providers = result.providers;
      this.providerLabels = result.providerLabels;
      this.errorMsg = result.error;
    } catch {
      if (!this.disposed && request === this.metricsRequest) {
        this.errorMsg = 'Overview data could not be loaded. Refresh the page to try again.';
      }
    } finally {
      if (!this.disposed && request === this.metricsRequest) this.loading = false;
    }
  };
}
