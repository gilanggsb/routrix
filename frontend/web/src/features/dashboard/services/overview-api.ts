import { apiRequest, type ProviderConnection, type UsageBreakdownItem, type UsageStatsResponse } from '../../../lib/api-client';
import { subscribeEventSource } from '../../../lib/event-source';
import type { UsageLiveSnapshot } from '../../usage/logic/topology';
import { providerOverview, validateLiveSnapshot, type ProviderOverviewItem } from '../logic/overview-live';
import { API_ROUTES } from '../../../lib/routes';
import { fetchUsageBreakdown, fetchUsageSummary } from '../../usage/services/usage-api';

export async function fetchOverviewUsage(): Promise<{
  today: UsageStatsResponse | null;
  week: UsageStatsResponse | null;
  models: UsageBreakdownItem[] | null;
  modelsTruncated: boolean;
}> {
  const [today, week, breakdown] = await Promise.all([
    fetchUsageSummary('today'), fetchUsageSummary('7d'), fetchUsageBreakdown('7d', 50)
  ]);
  return {
    today: today.ok ? today.data : null,
    week: week.ok ? week.data : null,
    models: breakdown.ok ? breakdown.data.models.items : null,
    modelsTruncated: breakdown.ok && breakdown.data.models.truncated
  };
}

export function subscribeOverviewStream(
  onSnapshot: (snapshot: UsageLiveSnapshot) => void,
  onOpen: () => void,
  onError: () => void
): () => void {
  return subscribeEventSource(API_ROUTES.usageStream, {
    onMessage: (data) => {
      try {
        const raw: unknown = JSON.parse(data);
        if (!validateLiveSnapshot(raw)) {
          onError();
          return;
        }
        onSnapshot(raw);
      } catch {
        onError();
      }
    },
    onOpen,
    onError
  });
}

export interface OverviewMetrics {
  providers: number | null;
  nodes: number | null;
  keys: number | null;
  aliases: number | null;
  combos: number | null;
  proxyPools: number | null;
  totalRequests: number | null;
  totalTokens: number | null;
}

export async function fetchOverviewMetrics(): Promise<{
  metrics: OverviewMetrics;
  providers: ProviderOverviewItem[] | null;
  error: string;
}> {
  const [prov, nodes, keys, models, combos, pools, usage] = await Promise.all([
    apiRequest<{ connections: ProviderConnection[] }>(API_ROUTES.providers),
    apiRequest<{ nodes: unknown[] }>(API_ROUTES.providerNodes),
    apiRequest<{ apiKeys: unknown[] }>(API_ROUTES.keys),
    apiRequest<{ aliases: Record<string, string> }>(API_ROUTES.models),
    apiRequest<{ combos: unknown[] }>(API_ROUTES.combos),
    apiRequest<{ proxyPools: unknown[] }>(API_ROUTES.proxyPools),
    apiRequest<UsageStatsResponse>(API_ROUTES.usageStats)
  ]);

  const failed = [prov, nodes, keys, models, combos, pools, usage].some((r) => !r.ok);
  return {
    error: failed ? 'Some overview data could not be loaded. Refresh the page to try again.' : '',
    providers: prov.ok ? providerOverview(prov.data.connections) : null,
    metrics: {
      providers: prov.ok ? prov.data.connections.length : null,
      nodes: nodes.ok ? nodes.data.nodes.length : null,
      keys: keys.ok ? keys.data.apiKeys.length : null,
      aliases: models.ok ? Object.keys(models.data.aliases).length : null,
      combos: combos.ok ? combos.data.combos.length : null,
      proxyPools: pools.ok ? pools.data.proxyPools.length : null,
      totalRequests: usage.ok ? usage.data.totalRequests : null,
      totalTokens: usage.ok ? usage.data.totalPromptTokens + usage.data.totalCompletionTokens : null
    }
  };
}
