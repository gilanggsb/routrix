import { fetchOverviewMetrics, type OverviewMetrics } from '../services/overview-api';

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

  load = async (): Promise<void> => {
    this.loading = true;
    const result = await fetchOverviewMetrics();
    this.metrics = result.metrics;
    this.errorMsg = result.error;
    this.loading = false;
  };
}
