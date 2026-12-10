import { apiRequest, type UsageStatsResponse } from '../../../lib/api-client';
import { API_ROUTES } from '../../../lib/routes';

export interface OverviewMetrics {
  providers: number;
  nodes: number;
  keys: number;
  aliases: number;
  combos: number;
  proxyPools: number;
  totalRequests: number;
  totalTokens: number;
}

export async function fetchOverviewMetrics(): Promise<{
  metrics: OverviewMetrics;
  error: string;
}> {
  const [prov, nodes, keys, models, combos, pools, usage] = await Promise.all([
    apiRequest<{ connections: unknown[] }>(API_ROUTES.providers),
    apiRequest<{ nodes: unknown[] }>(API_ROUTES.providerNodes),
    apiRequest<{ apiKeys: unknown[] }>(API_ROUTES.keys),
    apiRequest<{ aliases: Record<string, string> }>(API_ROUTES.models),
    apiRequest<{ combos: unknown[] }>(API_ROUTES.combos),
    apiRequest<{ proxyPools: unknown[] }>(API_ROUTES.proxyPools),
    apiRequest<UsageStatsResponse>(API_ROUTES.usageStats)
  ]);

  const failed = [prov, nodes, keys, models, combos, pools, usage].find((r) => !r.ok);
  const error = failed && !failed.ok ? failed.error : '';

  return {
    error,
    metrics: {
      providers: prov.ok ? prov.data.connections.length : 0,
      nodes: nodes.ok ? nodes.data.nodes.length : 0,
      keys: keys.ok ? keys.data.apiKeys.length : 0,
      aliases: models.ok ? Object.keys(models.data.aliases).length : 0,
      combos: combos.ok ? combos.data.combos.length : 0,
      proxyPools: pools.ok ? pools.data.proxyPools.length : 0,
      totalRequests: usage.ok ? usage.data.totalRequests : 0,
      totalTokens: usage.ok
        ? usage.data.totalPromptTokens + usage.data.totalCompletionTokens
        : 0
    }
  };
}
