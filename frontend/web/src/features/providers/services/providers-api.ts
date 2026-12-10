import {
  apiRequest,
  formatApiError,
  type ApiCallResult,
  type ProviderConnection,
  type ProviderNode
} from '../../../lib/api-client';

export interface ProviderConnectionPayload {
  id: string;
  provider: string;
  authType: string;
  name: string;
  priority: number;
  isActive: boolean;
  data: Record<string, unknown>;
}

export interface ProviderNodePayload {
  id: string;
  type: string;
  name: string;
  data: Record<string, unknown>;
}

export async function fetchProvidersAndNodes(): Promise<{
  connections: ProviderConnection[];
  nodes: ProviderNode[];
  error: string;
}> {
  const [connRes, nodeRes] = await Promise.all([
    apiRequest<{ connections: ProviderConnection[] }>('/api/providers'),
    apiRequest<{ nodes: ProviderNode[] }>('/api/provider-nodes')
  ]);

  let error = '';
  if (!connRes.ok) error = formatApiError(connRes);
  else if (!nodeRes.ok) error = formatApiError(nodeRes);

  return {
    connections: connRes.ok ? connRes.data.connections : [],
    nodes: nodeRes.ok ? nodeRes.data.nodes : [],
    error
  };
}

export async function saveProviderConnection(
  editingId: string | null,
  payload: ProviderConnectionPayload
): Promise<ApiCallResult<{ connection: ProviderConnection }>> {
  return editingId
    ? apiRequest<{ connection: ProviderConnection }>(
        `/api/providers/${encodeURIComponent(editingId)}`,
        { method: 'PUT', body: payload }
      )
    : apiRequest<{ connection: ProviderConnection }>('/api/providers', {
        method: 'POST',
        body: payload
      });
}

export async function deleteProviderConnection(id: string): Promise<ApiCallResult<unknown>> {
  return apiRequest(`/api/providers/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

export async function saveProviderNode(
  editingId: string | null,
  payload: ProviderNodePayload
): Promise<ApiCallResult<{ node: ProviderNode }>> {
  return editingId
    ? apiRequest<{ node: ProviderNode }>(
        `/api/provider-nodes/${encodeURIComponent(editingId)}`,
        { method: 'PUT', body: payload }
      )
    : apiRequest<{ node: ProviderNode }>('/api/provider-nodes', {
        method: 'POST',
        body: payload
      });
}

export async function deleteProviderNode(id: string): Promise<ApiCallResult<unknown>> {
  return apiRequest(`/api/provider-nodes/${encodeURIComponent(id)}`, { method: 'DELETE' });
}

export async function validateOutboundTarget(
  baseUrl: string
): Promise<ApiCallResult<Record<string, unknown>>> {
  return apiRequest<Record<string, unknown>>('/api/providers/validate', {
    method: 'POST',
    body: { baseUrl }
  });
}
