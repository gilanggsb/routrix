import { apiRequest, formatApiError, type ApiCallResult, type ProxyPool } from '../../../lib/api-client.ts';
import { API_ROUTES } from '../../../lib/routes.ts';

export interface ProxyPoolPayload {
  id: string;
  isActive: boolean;
  testStatus: string | null;
  data: Record<string, unknown>;
}

export async function listProxyPools(): Promise<{ proxyPools: ProxyPool[]; error: string }> {
  const res = await apiRequest<{ proxyPools: ProxyPool[] }>(API_ROUTES.proxyPools);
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
        API_ROUTES.proxyPoolById(editingId),
        { method: 'PUT', body: payload }
      )
    : apiRequest<{ proxyPool: ProxyPool }>(API_ROUTES.proxyPools, {
        method: 'POST',
        body: payload
      });
}

export async function deleteProxyPool(id: string): Promise<ApiCallResult<unknown>> {
  return apiRequest(API_ROUTES.proxyPoolById(id), { method: 'DELETE' });
}

export async function testProxyPool(
  id: string
): Promise<ApiCallResult<{ valid: boolean; testStatus: string; proxyPool: ProxyPool }>> {
  return apiRequest<{ valid: boolean; testStatus: string; proxyPool: ProxyPool }>(
    API_ROUTES.proxyPoolTestById(id),
    { method: 'POST', body: {} }
  );
}
