import { fetchOverviewMetrics, fetchOverviewUsage, subscribeOverviewStream, type OverviewMetrics } from '../services/overview-api';
import type { ProviderOverviewItem } from '../logic/overview-live';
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
  streamStatus = $state<'connecting' | 'live' | 'reconnecting'>('connecting');
  snapshot = $state<UsageLiveSnapshot | null>(null);

  connectStream = (): (() => void) => subscribeOverviewStream(
    (snapshot) => { this.snapshot = snapshot; this.streamStatus = 'live'; },
    () => { this.streamStatus = 'connecting'; },
    () => { this.streamStatus = 'reconnecting'; }
  );

  usageLoading = $state(true);
  today = $state<UsageStatsResponse | null>(null);
  week = $state<UsageStatsResponse | null>(null);
  models = $state<UsageBreakdownItem[] | null>(null);
  modelsTruncated = $state(false);

  loadUsage = async (): Promise<void> => {
    const result = await fetchOverviewUsage();
    this.today = result.today;
    this.week = result.week;
    this.models = result.models;
    this.modelsTruncated = result.modelsTruncated;
    this.usageLoading = false;
  };

  load = async (): Promise<void> => {
    this.loading = true;
    void this.loadUsage();
    const result = await fetchOverviewMetrics();
    this.metrics = result.metrics;
    this.providers = result.providers;
    this.errorMsg = result.error;
    this.loading = false;
  };
}
