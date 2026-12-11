import {
  apiRequest,
  formatApiError,
  type ApiCallResult,
  type ComboItem
} from '../../../lib/api-client.ts';
import { API_ROUTES } from '../../../lib/routes.ts';

export interface ComboPayload {
  id: string;
  name: string;
  kind: string;
  models: string[];
}

export async function fetchModelsAndCombos(): Promise<{
  aliases: Record<string, string>;
  combos: ComboItem[];
  models: string[];
  error: string;
}> {
  const [modelRes, comboRes] = await Promise.all([
    apiRequest<{ aliases: Record<string, string>; models: string[] }>(API_ROUTES.models),
    apiRequest<{ combos: ComboItem[] }>(API_ROUTES.combos)
  ]);

  let error = '';
  if (!modelRes.ok) error = formatApiError(modelRes);
  else if (!comboRes.ok) error = formatApiError(comboRes);

  return {
    aliases: modelRes.ok ? modelRes.data.aliases : {},
    combos: comboRes.ok ? comboRes.data.combos : [],
    models: modelRes.ok && Array.isArray(modelRes.data.models) ? modelRes.data.models : [],
    error
  };
}

export async function saveModelAlias(
  alias: string,
  model: string
): Promise<ApiCallResult<{ alias: string; model: string }>> {
  return apiRequest<{ alias: string; model: string }>(API_ROUTES.models, {
    method: 'PUT',
    body: { alias, model }
  });
}

export async function deleteModelAlias(alias: string): Promise<ApiCallResult<unknown>> {
  return apiRequest(API_ROUTES.modelAlias, {
    method: 'DELETE',
    body: { alias }
  });
}

export async function saveCombo(
  editingId: string | null,
  payload: ComboPayload
): Promise<ApiCallResult<{ combo: ComboItem }>> {
  return editingId
    ? apiRequest<{ combo: ComboItem }>(API_ROUTES.comboById(editingId), {
        method: 'PUT',
        body: payload
      })
    : apiRequest<{ combo: ComboItem }>(API_ROUTES.combos, {
        method: 'POST',
        body: payload
      });
}

export async function deleteCombo(id: string): Promise<ApiCallResult<unknown>> {
  return apiRequest(API_ROUTES.comboById(id), { method: 'DELETE' });
}
