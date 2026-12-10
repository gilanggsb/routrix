import {
  apiRequest,
  formatApiError,
  type ApiCallResult,
  type ApiKeyMeta
} from '../../../lib/api-client';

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
  const res = await apiRequest<{ apiKeys: ApiKeyMeta[] }>('/api/keys');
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
    return apiRequest<{ apiKey: ApiKeyMeta }>(`/api/keys/${encodeURIComponent(editingId)}`, {
      method: 'PUT',
      body: updateBody
    });
  }
  return apiRequest<{ apiKey: ApiKeyMeta }>('/api/keys', {
    method: 'POST',
    body: payload
  });
}

export async function deleteApiKey(id: string): Promise<ApiCallResult<unknown>> {
  return apiRequest(`/api/keys/${encodeURIComponent(id)}`, { method: 'DELETE' });
}
