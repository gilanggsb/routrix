import {
  apiRequest,
  formatApiError,
  type RequestDetailItem,
  type UsageHistoryItem,
  type UsageStatsResponse
} from '../../../lib/api-client';

export async function fetchUsageAll(): Promise<{
  stats: UsageStatsResponse | null;
  history: UsageHistoryItem[];
  details: RequestDetailItem[];
  error: string;
}> {
  const [statsRes, historyRes, detailsRes] = await Promise.all([
    apiRequest<UsageStatsResponse>('/api/usage/stats'),
    apiRequest<{ history: UsageHistoryItem[] }>('/api/usage/history'),
    apiRequest<{ details: RequestDetailItem[] }>('/api/usage/request-details')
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
