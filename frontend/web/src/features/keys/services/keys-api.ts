import {
  apiRequest,
  formatApiError,
  type ApiCallResult,
  type ApiKeyMeta,
  type ComboItem,
  type ProviderConnection,
  type ProviderNode
} from '../../../lib/api-client';
import { API_ROUTES } from '../../../lib/routes';

export interface CreateApiKeyPayload {
  id: string;
  name: string;
  plaintextKey: string;
  isActive: boolean;
  accessRestricted: boolean;
  accessAllow: string | null;
}

export interface UpdateApiKeyPayload {
  name: string;
  isActive: boolean;
  accessRestricted: boolean;
  accessAllow: string | null;
}

export async function listApiKeys(): Promise<{ apiKeys: ApiKeyMeta[]; error: string }> {
  const res = await apiRequest<{ apiKeys: ApiKeyMeta[] }>(API_ROUTES.keys);
  return {
    apiKeys: res.ok ? res.data.apiKeys : [],
    error: res.ok ? '' : formatApiError(res)
  };
}

export async function saveApiKey(
  editingId: string | null,
  payload: CreateApiKeyPayload
): Promise<ApiCallResult<{ apiKey: ApiKeyMeta }>> {
  if (editingId) {
    const updateBody: UpdateApiKeyPayload = {
      name: payload.name,
      isActive: payload.isActive,
      accessRestricted: payload.accessRestricted,
      accessAllow: payload.accessAllow
    };
    return apiRequest<{ apiKey: ApiKeyMeta }>(API_ROUTES.keyById(editingId), {
      method: 'PUT',
      body: updateBody
    });
  }
  return apiRequest<{ apiKey: ApiKeyMeta }>(API_ROUTES.keys, {
    method: 'POST',
    body: payload
  });
}

export async function deleteApiKey(id: string): Promise<ApiCallResult<unknown>> {
  return apiRequest(API_ROUTES.keyById(id), { method: 'DELETE' });
}

export async function fetchKeyAccessCatalog(): Promise<{
  combos: ComboItem[];
  aliases: Record<string, string>;
  models: string[];
  connections: ProviderConnection[];
  nodes: ProviderNode[];
  error: string;
}> {
  const [combosRes, modelsRes, providersRes, nodesRes] = await Promise.all([
    apiRequest<{ combos: ComboItem[] }>(API_ROUTES.combos),
    apiRequest<{ aliases: Record<string, string>; models: string[] }>(API_ROUTES.models),
    apiRequest<{ connections: ProviderConnection[] }>(API_ROUTES.providers),
    apiRequest<{ nodes: ProviderNode[] }>(API_ROUTES.providerNodes)
  ]);

  let error = '';
  if (!combosRes.ok) error = formatApiError(combosRes);
  else if (!modelsRes.ok) error = formatApiError(modelsRes);
  else if (!providersRes.ok) error = formatApiError(providersRes);
  else if (!nodesRes.ok) error = formatApiError(nodesRes);

  return {
    combos: combosRes.ok && Array.isArray(combosRes.data.combos) ? combosRes.data.combos : [],
    aliases: modelsRes.ok && modelsRes.data.aliases ? modelsRes.data.aliases : {},
    models: modelsRes.ok && Array.isArray(modelsRes.data.models) ? modelsRes.data.models : [],
    connections:
      providersRes.ok && Array.isArray(providersRes.data.connections)
        ? providersRes.data.connections
        : [],
    nodes: nodesRes.ok && Array.isArray(nodesRes.data.nodes) ? nodesRes.data.nodes : [],
    error
  };
}
