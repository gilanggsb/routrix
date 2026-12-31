import { apiRequest, type ApiCallResult } from '../../../lib/api-client';
import { API_ROUTES } from '../../../lib/routes';
import {
  buildHistoryQueryString,
  type CustomModelItem,
  type LibraryModel,
  type ProbeHistoryFilters,
  type ProbeHistoryPage,
  type ProbeMode,
  type ProbeProtocol,
  type ProbeRunSnapshot,
  type ProviderSummary
} from '../logic/probe-pure';

export async function fetchCustomModels(
  baseUrl: string,
  apiKey: string
): Promise<ApiCallResult<{ models: CustomModelItem[] }>> {
  return apiRequest<{ models: CustomModelItem[] }>(API_ROUTES.probeCustomModels, {
    method: 'POST',
    body: { baseUrl, apiKey }
  });
}

export interface StartProbePayload {
  mode: ProbeMode;
  providerId?: string;
  model: string;
  protocol: ProbeProtocol;
  claim?: string;
  baseUrl?: string;
  apiKey?: string;
}

export async function startProbeRun(
  payload: StartProbePayload
): Promise<ApiCallResult<{ id: string; activeRunId?: string; error?: string }>> {
  return apiRequest<{ id: string; activeRunId?: string; error?: string }>(API_ROUTES.probeRuns, {
    method: 'POST',
    body: payload
  });
}

export async function getProbeRun(id: string): Promise<ApiCallResult<ProbeRunSnapshot>> {
  return apiRequest<ProbeRunSnapshot>(API_ROUTES.probeRunById(id), { method: 'GET' });
}

export async function cancelProbeRun(id: string): Promise<ApiCallResult<{ ok: boolean; cancelled: boolean }>> {
  return apiRequest<{ ok: boolean; cancelled: boolean }>(API_ROUTES.probeRunById(id), {
    method: 'DELETE'
  });
}

export async function fetchProbeHistory(
  filters: ProbeHistoryFilters,
  page: number
): Promise<ApiCallResult<ProbeHistoryPage>> {
  const qs = buildHistoryQueryString(filters, page);
  return apiRequest<ProbeHistoryPage>(`${API_ROUTES.probeHistory}?${qs}`, { method: 'GET' });
}

export async function clearProbeHistory(): Promise<ApiCallResult<{ deleted: number }>> {
  return apiRequest<{ deleted: number }>(API_ROUTES.probeHistory, { method: 'DELETE' });
}

export async function fetchProbeLibrary(): Promise<
  ApiCallResult<{ ready: boolean; version?: string; builtAt?: string; models: LibraryModel[] }>
> {
  return apiRequest<{ ready: boolean; version?: string; builtAt?: string; models: LibraryModel[] }>(
    API_ROUTES.probeLibrary,
    { method: 'GET' }
  );
}

export async function fetchProbeTargets(): Promise<{
  providers: ProviderSummary[];
  models: string[];
}> {
  const [provRes, modelsRes] = await Promise.all([
    apiRequest<{ connections?: Array<Record<string, unknown>> }>(API_ROUTES.providers),
    apiRequest<{ data?: Array<{ id?: string }>; models?: Array<{ id?: string }> }>(API_ROUTES.models)
  ]);

  const providers: ProviderSummary[] = [];
  if (provRes.ok && Array.isArray(provRes.data.connections)) {
    for (const c of provRes.data.connections) {
      const id = typeof c.id === 'string' ? c.id : '';
      if (!id) continue;
      const psd =
        c.providerSpecificData && typeof c.providerSpecificData === 'object'
          ? (c.providerSpecificData as Record<string, unknown>)
          : {};
      const prefix = typeof psd.prefix === 'string' && psd.prefix.trim() ? psd.prefix.trim() : id;
      const rawModels = Array.isArray(psd.models) ? psd.models : [];
      const models = rawModels.filter((m): m is string => typeof m === 'string' && m.trim().length > 0);
      providers.push({
        id,
        name: typeof c.name === 'string' && c.name.trim() ? c.name.trim() : id,
        provider: typeof c.provider === 'string' ? c.provider : '',
        prefix,
        isActive: c.isActive !== false,
        models
      });
    }
  }

  const modelSet = new Set<string>();
  if (modelsRes.ok) {
    const list = modelsRes.data.data ?? modelsRes.data.models ?? [];
    for (const item of list) {
      if (typeof item.id === 'string' && item.id.trim()) {
        modelSet.add(item.id.trim());
      }
    }
  }

  return {
    providers,
    models: Array.from(modelSet).sort()
  };
}
