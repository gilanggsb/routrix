import { apiRequest, formatApiError, type ApiCallResult, type ProxyPool } from '../../../lib/api-client';

export interface ProxyPoolPayload {
  id: string;
  isActive: boolean;
  testStatus: string | null;
  data: Record<string, unknown>;
}

export async function listProxyPools(): Promise<{ proxyPools: ProxyPool[]; error: string }> {
  const res = await apiRequest<{ proxyPools: ProxyPool[] }>('/api/proxy-pools');
  return {
    proxyPools: res.ok ? res.data.proxyPools : [],
    error: res.ok ? '' : formatApiError(res)
  };
}

export async function saveProxyPool(
  editingId: string | null,
  payload: ProxyPoolPayload
): Promise<ApiCallResult<{ proxyPool: ProxyPool }>> {
  return editingId
    ? apiRequest<{ proxyPool: ProxyPool }>(
        `/api/proxy-pools/${encodeURIComponent(editingId)}`,
        { method: 'PUT', body: payload }
      )
    : apiRequest<{ proxyPool: ProxyPool }>('/api/proxy-pools', {
        method: 'POST',
        body: payload
      });
}

export async function deleteProxyPool(id: string): Promise<ApiCallResult<unknown>> {
  return apiRequest(`/api/proxy-pools/${encodeURIComponent(id)}`, { method: 'DELETE' });
}
