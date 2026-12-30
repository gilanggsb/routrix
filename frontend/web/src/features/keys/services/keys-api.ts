import {
  apiRequest,
  formatApiError,
  type ApiCallResult,
  type ApiKeyMeta,
  type ApiKeyPrivacyPolicy
} from '../../../lib/api-client.ts';
import { API_ROUTES } from '../../../lib/routes.ts';
import {
  extractPrivacyFirewallConfig,
  type PrivacyFirewallConfig
} from '../../settings/logic/privacy-pure.ts';
export { fetchModelPickerCatalog as fetchKeyAccessCatalog } from '../../dashboard/services/model-picker-api.ts';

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

export interface ApiKeyLimitsPayload {
  dailyTokenLimit: number | null;
  monthlyTokenLimit: number | null;
  lifetimeTokenLimit: number | null;
  rpmLimit: number | null;
  concurrentLimit: number | null;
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

/** Limits plus the optional privacy override: omit to keep it, null to clear it, an object to set it. */
export interface ApiKeyUpdatePayload extends ApiKeyLimitsPayload {
  privacyPolicy?: ApiKeyPrivacyPolicy | null;
}

export async function updateApiKeyLimits(
  id: string,
  payload: ApiKeyUpdatePayload
): Promise<ApiCallResult<{ apiKey: ApiKeyMeta }>> {
  return apiRequest<{ apiKey: ApiKeyMeta }>(API_ROUTES.keyById(id), {
    method: 'PUT',
    body: payload
  });
}

export async function deleteApiKey(id: string): Promise<ApiCallResult<unknown>> {
  return apiRequest(API_ROUTES.keyById(id), { method: 'DELETE' });
}

/** Global privacy policy, for the key modal. Falls back to the default policy when the call fails. */
export async function fetchGlobalPrivacyPolicy(): Promise<PrivacyFirewallConfig> {
  const res = await apiRequest<Record<string, unknown>>(API_ROUTES.settings);
  return extractPrivacyFirewallConfig(res.ok ? res.data : {});
}
