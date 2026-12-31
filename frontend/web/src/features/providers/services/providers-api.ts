import {
  apiRequest,
  formatApiError,
  type ApiCallResult,
  type ProviderConnection,
  type ProviderNode
} from '../../../lib/api-client.ts';
import type { ModelMetaMap } from '../logic/providers-pure.ts';
import { API_ROUTES, AUTH_HEADERS } from '../../../lib/routes.ts';

export interface ProviderConnectionPayload {
  id: string;
  provider: string;
  authType: string;
  name: string;
  priority: number;
  isActive: boolean;
  prefix?: string;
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
    apiRequest<{ connections: ProviderConnection[] }>(API_ROUTES.providers),
    apiRequest<{ nodes: ProviderNode[] }>(API_ROUTES.providerNodes)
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

/**
 * Options for a write that the server may gate with the dashboard password. A wrong password
 * answers 401, which must not sign the user out.
 */
export function reauthOptions(reauthPassword: string) {
  return reauthPassword
    ? {
        extraHeaders: { [AUTH_HEADERS.reauthPassword]: reauthPassword },
        allowReauthDenied: true
      }
    : {};
}

export async function saveProviderConnection(
  editingId: string | null,
  payload: ProviderConnectionPayload,
  reauthPassword = ''
): Promise<ApiCallResult<{ connection: ProviderConnection }>> {
  return editingId
    ? apiRequest<{ connection: ProviderConnection }>(
        API_ROUTES.providerById(editingId),
        { method: 'PUT', body: payload, ...reauthOptions(reauthPassword) }
      )
    : apiRequest<{ connection: ProviderConnection }>(API_ROUTES.providers, {
        method: 'POST',
        body: payload,
        ...reauthOptions(reauthPassword)
      });
}

export async function deleteProviderConnection(id: string): Promise<ApiCallResult<unknown>> {
  return apiRequest(API_ROUTES.providerById(id), { method: 'DELETE' });
}

export async function saveProviderNode(
  editingId: string | null,
  payload: ProviderNodePayload,
  reauthPassword = ''
): Promise<ApiCallResult<{ node: ProviderNode }>> {
  return editingId
    ? apiRequest<{ node: ProviderNode }>(
        API_ROUTES.providerNodeById(editingId),
        { method: 'PUT', body: payload, ...reauthOptions(reauthPassword) }
      )
    : apiRequest<{ node: ProviderNode }>(API_ROUTES.providerNodes, {
        method: 'POST',
        body: payload,
        ...reauthOptions(reauthPassword)
      });
}

export async function deleteProviderNode(
  id: string,
  reauthPassword = ''
): Promise<ApiCallResult<unknown>> {
  return apiRequest(API_ROUTES.providerNodeById(id), {
    method: 'DELETE',
    ...reauthOptions(reauthPassword)
  });
}

export async function validateOutboundTarget(
  baseUrl: string
): Promise<ApiCallResult<Record<string, unknown>>> {
  return apiRequest<Record<string, unknown>>(API_ROUTES.providersValidate, {
    method: 'POST',
    body: { baseUrl }
  });
}

export async function validateProviderConnection(
  connectionId: string
): Promise<ApiCallResult<{ valid: boolean; status: number; fallback?: 'models' | null; baseStatus?: number | null }>> {
  return apiRequest<{ valid: boolean; status: number; fallback?: 'models' | null; baseStatus?: number | null }>(API_ROUTES.providersValidate, {
    method: 'POST',
    body: { connectionId }
  });
}

export async function validateConnectionDraft(
  payload: {
    connectionId?: string;
    baseUrl?: string;
    apiKey?: string;
    headers?: { name: string; value: string }[];
  },
  reauthPassword = ''
): Promise<ApiCallResult<{ valid: boolean; status: number; fallback?: 'models' | null; baseStatus?: number | null }>> {
  return apiRequest<{ valid: boolean; status: number; fallback?: 'models' | null; baseStatus?: number | null }>(API_ROUTES.providersValidate, {
    method: 'POST',
    body: payload,
    ...reauthOptions(reauthPassword)
  });
}

export async function validateProviderNode(
  nodeId: string
): Promise<ApiCallResult<{ valid: boolean; status: number; fallback?: 'models' | null; baseStatus?: number | null }>> {
  return apiRequest<{ valid: boolean; status: number; fallback?: 'models' | null; baseStatus?: number | null }>(API_ROUTES.providerNodesValidate, {
    method: 'POST',
    body: { nodeId }
  });
}

export async function fetchProviderModelCatalog(): Promise<{
  aliases: Record<string, string>;
  models: string[];
  meta: ModelMetaMap;
  prefixes: Record<string, string>;
  error: string;
}> {
  const res = await apiRequest<{
    aliases: Record<string, string>;
    models: string[];
    modelMeta?: ModelMetaMap;
    providerPrefixes?: Record<string, string>;
  }>(API_ROUTES.models);
  return {
    aliases: res.ok && res.data.aliases ? res.data.aliases : {},
    models: res.ok && Array.isArray(res.data.models) ? res.data.models : [],
    meta: (res.ok && res.data.modelMeta) || {},
    prefixes: (res.ok && res.data.providerPrefixes) || {},
    error: res.ok ? '' : formatApiError(res)
  };
}

export async function fetchProviderUpstreamModels(
  connectionId: string
): Promise<ApiCallResult<unknown>> {
  return apiRequest<unknown>(API_ROUTES.providerModelsById(connectionId));
}

export async function saveProviderModel(
  fullModel: string,
  capabilities?: string[]
): Promise<ApiCallResult<{ alias: string; model: string }>> {
  return apiRequest<{ alias: string; model: string }>(API_ROUTES.models, {
    method: 'PUT',
    body: { alias: fullModel, model: fullModel, ...(capabilities ? { capabilities } : {}) }
  });
}

export async function saveProviderPrefix(
  providerId: string,
  prefix: string
): Promise<ApiCallResult<{ provider: string; prefix: string }>> {
  return apiRequest<{ provider: string; prefix: string }>(
    API_ROUTES.providerPrefixById(providerId),
    { method: 'PUT', body: { prefix } }
  );
}

export interface BulkDeleteModelsResult {
  deleted: string[];
  deletedCount: number;
  notFound: string[];
  removedAliases: string[];
  updatedCombos: string[];
}

export async function deleteProviderModel(aliasKey: string): Promise<ApiCallResult<unknown>> {
  return apiRequest(API_ROUTES.modelAlias, {
    method: 'DELETE',
    body: { alias: aliasKey }
  });
}

export async function deleteProviderModels(
  aliases: ReadonlyArray<string>,
  cleanupReferences = false
): Promise<ApiCallResult<BulkDeleteModelsResult>> {
  return apiRequest<BulkDeleteModelsResult>(API_ROUTES.modelAliasBulkDelete, {
    method: 'POST',
    body: { aliases: [...aliases], cleanupReferences }
  });
}

export async function testProviderModel(
  fullModel: string
): Promise<ApiCallResult<Record<string, unknown>>> {
  return apiRequest<Record<string, unknown>>(API_ROUTES.dashboardChatCompletions, {
    method: 'POST',
    // The server keeps the outcome as the model's last test.
    extraHeaders: { 'x-routrix-model-test': '1' },
    body: {
      model: fullModel,
      messages: [{ role: 'user', content: 'ping' }],
      max_tokens: 1,
      stream: false
    }
  });
}
