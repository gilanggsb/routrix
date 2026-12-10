import {
  apiRequest,
  formatApiError,
  type ApiCallResult,
  type RequestDetailItem,
  type UsageHistoryItem,
  type UsageStatsResponse
} from '../../../lib/api-client';
import { API_ROUTES } from '../../../lib/routes';

export interface PricingRate {
  input: number;
  output: number;
}

export interface PricingSnapshot {
  rates: Record<string, PricingRate>;
  overrides: Record<string, PricingRate>;
}

export async function fetchUsageAll(): Promise<{
  stats: UsageStatsResponse | null;
  history: UsageHistoryItem[];
  details: RequestDetailItem[];
  pricing: PricingSnapshot;
  error: string;
}> {
  const [statsRes, historyRes, detailsRes, pricingRes] = await Promise.all([
    apiRequest<UsageStatsResponse>(API_ROUTES.usageStats),
    apiRequest<{ history: UsageHistoryItem[] }>(API_ROUTES.usageHistory),
    apiRequest<{ details: RequestDetailItem[] }>(API_ROUTES.usageRequestDetails),
    apiRequest<PricingSnapshot>(API_ROUTES.pricing)
  ]);

  let error = '';
  if (!statsRes.ok) error = formatApiError(statsRes);
  else if (!historyRes.ok) error = formatApiError(historyRes);
  else if (!detailsRes.ok) error = formatApiError(detailsRes);
  else if (!pricingRes.ok) error = formatApiError(pricingRes);

  return {
    stats: statsRes.ok ? statsRes.data : null,
    history: historyRes.ok ? historyRes.data.history : [],
    details: detailsRes.ok ? detailsRes.data.details : [],
    pricing: pricingRes.ok ? pricingRes.data : { rates: {}, overrides: {} },
    error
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
