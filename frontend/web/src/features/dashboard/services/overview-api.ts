import { apiRequest, type ProviderConnection, type UsageBreakdownItem, type UsageModelProviderDetail, type UsageStatsResponse } from '../../../lib/api-client';
import { subscribeEventSource } from '../../../lib/event-source';
import type { UsageLiveSnapshot } from '../../usage/logic/topology';
import { providerOverview, validateLiveSnapshot, type ProviderOverviewItem } from '../logic/overview-live';
import { API_ROUTES } from '../../../lib/routes';
import { fetchUsageBreakdown, fetchUsageSummary } from '../../usage/services/usage-api';

export async function fetchOverviewUsage(): Promise<{
  today: UsageStatsResponse | null;
  week: UsageStatsResponse | null;
  models: UsageBreakdownItem[] | null;
  modelDetails: UsageModelProviderDetail[] | null;
  modelsTruncated: boolean;
}> {
  const [today, week, breakdown] = await Promise.all([
    fetchUsageSummary('today'), fetchUsageSummary('7d'), fetchUsageBreakdown('7d', 50)
  ]);
  return {
    today: today.ok ? today.data : null,
    week: week.ok ? week.data : null,
    models: breakdown.ok ? breakdown.data.models.items : null,
    modelDetails: breakdown.ok ? breakdown.data.modelDetails ?? null : null,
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

export interface OverviewRouting {
  combos: Array<{ id: string; name: string; kind: string; modelCount: number }>;
  aliases: Array<{ name: string; target: string }>;
}

function normalizeOverviewRouting(
  aliasesValue: unknown,
  combosValue: unknown
): OverviewRouting {
  const aliases = aliasesValue && typeof aliasesValue === 'object'
    ? Object.entries(aliasesValue as Record<string, unknown>).flatMap(([name, target]) =>
      typeof target === 'string' && name.trim() && target.trim()
        ? [{ name: name.trim(), target: target.trim() }]
        : [])
    : [];
  const combos = Array.isArray(combosValue)
    ? combosValue.flatMap((value) => {
      if (!value || typeof value !== 'object') return [];
      const raw = value as Record<string, unknown>;
      const id = typeof raw.id === 'string' ? raw.id.trim() : '';
      const name = typeof raw.name === 'string' ? raw.name.trim() : '';
      const kind = typeof raw.kind === 'string' ? raw.kind.trim() : '';
      const models = Array.isArray(raw.models) ? raw.models : [];
      return id && name ? [{ id, name, kind, modelCount: models.length }] : [];
    })
    : [];
  return { combos, aliases };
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
  providerLabels: Record<string, string>;
  error: string;
  routing: OverviewRouting | null;
  gatewayOrigin: string | null;
}> {
  const [prov, nodes, keys, models, combos, pools, usage, session] = await Promise.all([
    apiRequest<{ connections: ProviderConnection[] }>(API_ROUTES.providers),
    apiRequest<{ nodes: Array<{ id?: unknown; name?: unknown }> }>(API_ROUTES.providerNodes),
    apiRequest<{ apiKeys: unknown[] }>(API_ROUTES.keys),
    apiRequest<{ aliases: Record<string, string> }>(API_ROUTES.models),
    apiRequest<{ combos: unknown[] }>(API_ROUTES.combos),
    apiRequest<{ proxyPools: unknown[] }>(API_ROUTES.proxyPools),
    apiRequest<UsageStatsResponse>(API_ROUTES.usageStats),
    apiRequest<{ origin?: unknown }>(API_ROUTES.auth.session)
  ]);

  const failed = [prov, nodes, keys, models, combos, pools, usage].some((r) => !r.ok);
  return {
    error: failed ? 'Some overview data could not be loaded. Refresh the page to try again.' : '',
    routing: models.ok && combos.ok ? normalizeOverviewRouting(models.data.aliases, combos.data.combos) : null,
    gatewayOrigin: session.ok && typeof session.data.origin === 'string' ? session.data.origin : null,
    providers: prov.ok ? providerOverview(prov.data.connections) : null,
    providerLabels: nodes.ok ? Object.fromEntries(
      nodes.data.nodes.flatMap((node) => typeof node.id === 'string' && typeof node.name === 'string' && node.name.trim()
        ? [[node.id, node.name.trim()] as const] : [])
    ) : {},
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
