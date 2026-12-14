import {
  apiRequest,
  formatApiError,
  type ApiCallResult,
  type RequestDetailItem,
  type UsageBreakdownResponse,
  type UsageHistoryItem,
  type UsageStatsResponse
} from '../../../lib/api-client.ts';
import { API_ROUTES } from '../../../lib/routes.ts';
import {
  deduplicateTopologyProviders,
  normalizeLiveSnapshot,
  type TopologyProviderInput,
  type UsageLiveSnapshot
} from '../logic/topology.ts';

export const USAGE_PERIODS = ['today', '24h', '7d', '30d', '60d', 'all'] as const;
export type UsagePeriod = (typeof USAGE_PERIODS)[number];

export interface PricingRate {
  input: number;
  output: number;
}

export interface PricingSnapshot {
  rates: Record<string, PricingRate>;
  overrides: Record<string, PricingRate>;
}

export interface UsageHistoryPagination {
  page: number;
  pageSize: number;
  total: number;
  totalPages: number;
}

export interface UsageHistoryPage {
  history: UsageHistoryItem[];
  pagination: UsageHistoryPagination;
}

export interface UsageDetailsFilters {
  provider?: string;
  model?: string;
  status?: number;
  startDate?: string;
  endDate?: string;
}

export interface UsageDetailsPage {
  details: RequestDetailItem[];
  pagination: UsageHistoryPagination;
}

export interface UsageDetailsOptions {
  providers: string[];
  models: string[];
}

export function buildUsageQuery(
  params: { period?: UsagePeriod; page?: number; pageSize?: number } = {}
): string {
  const query = new URLSearchParams();
  if (params.period && params.period !== 'all') query.set('period', params.period);
  if (params.page !== undefined) query.set('page', String(params.page));
  if (params.pageSize !== undefined) query.set('pageSize', String(params.pageSize));
  const encoded = query.toString();
  return encoded ? `?${encoded}` : '';
}

export function buildUsageDetailsQuery(
  filters: UsageDetailsFilters = {},
  page = 1,
  pageSize = 100
): string {
  const query = new URLSearchParams();
  if (filters.provider) query.set('provider', filters.provider);
  if (filters.model) query.set('model', filters.model);
  if (filters.status !== undefined) query.set('status', String(filters.status));
  if (filters.startDate) query.set('startDate', filters.startDate);
  if (filters.endDate) query.set('endDate', filters.endDate);
  query.set('page', String(page));
  query.set('pageSize', String(pageSize));
  return `?${query.toString()}`;
}

export function usageStatsRoute(period: UsagePeriod): string {
  return `${API_ROUTES.usageStats}${buildUsageQuery({ period })}`;
}

export function usageBreakdownRoute(period: UsagePeriod, limit = 10): string {
  const query = buildUsageQuery({ period });
  const separator = query ? '&' : '?';
  return `${API_ROUTES.usageBreakdown}${query}${separator}limit=${limit}`;
}

export function usageHistoryRoute(period: UsagePeriod, page: number, pageSize = 20): string {
  return `${API_ROUTES.usageHistory}${buildUsageQuery({ period, page, pageSize })}`;
}

export function usageDetailsRoute(filters: UsageDetailsFilters = {}, page = 1, pageSize = 100): string {
  return `${API_ROUTES.usageRequestDetails}${buildUsageDetailsQuery(filters, page, pageSize)}`;
}

export async function fetchUsageSummary(
  period: UsagePeriod
): Promise<ApiCallResult<UsageStatsResponse>> {
  return apiRequest<UsageStatsResponse>(usageStatsRoute(period));
}

export async function fetchUsageBreakdown(
  period: UsagePeriod,
  limit = 10
): Promise<ApiCallResult<UsageBreakdownResponse>> {
  return apiRequest<UsageBreakdownResponse>(usageBreakdownRoute(period, limit));
}

export async function fetchUsageHistory(
  period: UsagePeriod,
  page: number,
  pageSize = 20
): Promise<ApiCallResult<UsageHistoryPage>> {
  return apiRequest<UsageHistoryPage>(usageHistoryRoute(period, page, pageSize));
}

export async function fetchUsageDetails(
  filters: UsageDetailsFilters = {},
  page = 1,
  pageSize = 100
): Promise<ApiCallResult<UsageDetailsPage>> {
  return apiRequest<UsageDetailsPage>(usageDetailsRoute(filters, page, pageSize));
}

export async function fetchUsageDetailsOptions(): Promise<ApiCallResult<UsageDetailsOptions>> {
  return apiRequest<UsageDetailsOptions>(API_ROUTES.usageRequestDetailsOptions);
}

export async function fetchPricing(): Promise<ApiCallResult<PricingSnapshot>> {
  return apiRequest<PricingSnapshot>(API_ROUTES.pricing);
}

/** Load the initial dashboard payload while retaining each partial result. */
export async function fetchUsageAll(period: UsagePeriod = 'all', page = 1): Promise<{
  stats: UsageStatsResponse | null;
  history: UsageHistoryItem[];
  pagination: UsageHistoryPagination;
  details: RequestDetailItem[];
  pricing: PricingSnapshot;
  errors: string[];
  error: string;
}> {
  const [statsRes, historyRes, detailsRes, pricingRes] = await Promise.all([
    fetchUsageSummary(period),
    fetchUsageHistory(period, page),
    fetchUsageDetails(),
    fetchPricing()
  ]);
  const errors = [statsRes, historyRes, detailsRes, pricingRes]
    .filter((result) => !result.ok)
    .map((result) => formatApiError(result));

  return {
    stats: statsRes.ok ? statsRes.data : null,
    history: historyRes.ok ? historyRes.data.history : [],
    pagination: historyRes.ok
      ? historyRes.data.pagination
      : { page, pageSize: 20, total: 0, totalPages: 0 },
    details: detailsRes.ok ? detailsRes.data.details : [],
    pricing: pricingRes.ok ? pricingRes.data : { rates: {}, overrides: {} },
    errors,
    error: errors[0] ?? ''
  };
}

export async function patchPricingRates(
  rates: Record<string, PricingRate>
): Promise<ApiCallResult<PricingSnapshot>> {
  return apiRequest<PricingSnapshot>(API_ROUTES.pricing, {
    method: 'PATCH',
    body: { rates }
  });
}

export async function deletePricingOverride(
  model: string
): Promise<ApiCallResult<PricingSnapshot & { deleted: number }>> {
  return apiRequest<PricingSnapshot & { deleted: number }>(API_ROUTES.pricingByModel(model), {
    method: 'DELETE'
  });
}

export async function fetchTopologyProviders(): Promise<TopologyProviderInput[]> {
  const [providersRes, nodesRes] = await Promise.all([
    apiRequest<{ connections?: Array<{ provider?: unknown; name?: unknown; isActive?: unknown }> }>(
      API_ROUTES.providers
    ),
    apiRequest<{ nodes?: Array<{ id?: unknown; name?: unknown }> }>(API_ROUTES.providerNodes)
  ]);
  const connections = providersRes.ok && Array.isArray(providersRes.data?.connections)
    ? providersRes.data.connections
    : [];
  const nodes = nodesRes.ok && Array.isArray(nodesRes.data?.nodes)
    ? nodesRes.data.nodes
    : [];
  return deduplicateTopologyProviders(connections, nodes);
}

export function subscribeUsageStream(
  onSnapshot: (snapshot: UsageLiveSnapshot) => void,
  onError?: () => void
): () => void {
  if (typeof EventSource === 'undefined') return () => {};
  const source = new EventSource(API_ROUTES.usageStream);
  source.onmessage = (event) => {
    try {
      const parsed = JSON.parse(event.data);
      const snapshot = normalizeLiveSnapshot(parsed);
      if (snapshot) onSnapshot(snapshot);
    } catch {
      // Ignore malformed SSE keepalive/frame payloads.
    }
  };
  source.onerror = () => {
    onError?.();
  };
  return () => {
    source.close();
  };
}
