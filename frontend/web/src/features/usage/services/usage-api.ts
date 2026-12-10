import {
  apiRequest,
  formatApiError,
  type RequestDetailItem,
  type UsageHistoryItem,
  type UsageStatsResponse
} from '../../../lib/api-client';
import { API_ROUTES } from '../../../lib/routes';

export async function fetchUsageAll(): Promise<{
  stats: UsageStatsResponse | null;
  history: UsageHistoryItem[];
  details: RequestDetailItem[];
  error: string;
}> {
  const [statsRes, historyRes, detailsRes] = await Promise.all([
    apiRequest<UsageStatsResponse>(API_ROUTES.usageStats),
    apiRequest<{ history: UsageHistoryItem[] }>(API_ROUTES.usageHistory),
    apiRequest<{ details: RequestDetailItem[] }>(API_ROUTES.usageRequestDetails)
  ]);

  let error = '';
  if (!statsRes.ok) error = formatApiError(statsRes);
  else if (!historyRes.ok) error = formatApiError(historyRes);
  else if (!detailsRes.ok) error = formatApiError(detailsRes);

  return {
    stats: statsRes.ok ? statsRes.data : null,
    history: historyRes.ok ? historyRes.data.history : [],
    details: detailsRes.ok ? detailsRes.data.details : [],
    error
  };
}
