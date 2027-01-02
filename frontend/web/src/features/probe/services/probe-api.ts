import { apiRequest, type ApiCallResult } from '../../../lib/api-client';
import { API_ROUTES } from '../../../lib/routes';
import { fetchModelPickerCatalog } from '../../dashboard/services/model-picker-api';
import {
  buildProviderCatalog,
  extractProviderModelRows
} from '../../providers/logic/providers-pure';
import {
  buildHistoryQueryString,
  type CustomModelItem,
  type LibraryModel,
  type ModelComboOption,
  type ProbeHistoryFilters,
  type ProbeHistoryPage,
  type ProbeMode,
  type ProbeProtocol,
  type ProbeRunSnapshot,
  type ProbeSampleDetail,
  type ProviderConnectionOption,
  type ProviderGroupOption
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

export async function getProbeSampleDetail(
  id: string,
  index: number
): Promise<ApiCallResult<ProbeSampleDetail>> {
  return apiRequest<ProbeSampleDetail>(API_ROUTES.probeRunSampleById(id, index), {
    method: 'GET'
  });
}

export async function cancelProbeRun(
  id: string
): Promise<ApiCallResult<{ ok: boolean; cancelled: boolean }>> {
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
  providerGroups: ProviderGroupOption[];
  modelCombos: ModelComboOption[];
}> {
  const catalogData = await fetchModelPickerCatalog();
  const catalog = buildProviderCatalog(catalogData.connections, catalogData.nodes);
  const allCards = [...catalog.customCards, ...catalog.builtinCards].filter(
    (card) => card.connections.length > 0
  );

  const providerGroups: ProviderGroupOption[] = allCards.map((card) => {
    const rows = extractProviderModelRows(card, catalogData.aliases, catalogData.models);
    const modelSet = new Set<string>(rows.map((r) => r.id));

    const connections: ProviderConnectionOption[] = card.connections.map((conn) => {
      const rawModels = Array.isArray(conn.data?.models)
        ? (conn.data.models as unknown[]).filter(
            (m): m is string => typeof m === 'string' && m.trim().length > 0
          )
        : [];
      for (const m of rawModels) modelSet.add(m.trim());
      const connPrefix =
        typeof conn.data?.prefix === 'string' && conn.data.prefix.trim()
          ? conn.data.prefix.trim()
          : card.prefix;
      return {
        id: conn.id,
        name: conn.name.trim() || card.name,
        prefix: connPrefix,
        isActive: conn.isActive,
        models: rawModels.length > 0 ? rawModels : Array.from(modelSet).sort()
      };
    });

    const groupModels = Array.from(modelSet).sort();
    for (const c of connections) {
      if (c.models.length === 0) c.models = groupModels;
    }

    return {
      id: card.id,
      name: card.name,
      prefix: card.prefix,
      connections,
      models: groupModels
    };
  });

  const modelCombos: ModelComboOption[] = [];
  const seen = new Set<string>();

  for (const combo of catalogData.combos) {
    const name = combo.name.trim();
    if (!name || seen.has(name.toLowerCase())) continue;
    seen.add(name.toLowerCase());
    modelCombos.push({
      value: name,
      label: name,
      kind: 'Combo',
      meta: `Combo (${combo.models?.length ?? 0} models)`
    });
  }

  for (const [alias, target] of Object.entries(catalogData.aliases)) {
    const clean = alias.trim();
    if (!clean || seen.has(clean.toLowerCase())) continue;
    seen.add(clean.toLowerCase());
    modelCombos.push({
      value: clean,
      label: clean,
      kind: 'Alias',
      meta: `Alias → ${target}`
    });
  }

  for (const model of catalogData.models) {
    const clean = model.trim();
    if (!clean || seen.has(clean.toLowerCase())) continue;
    seen.add(clean.toLowerCase());
    modelCombos.push({
      value: clean,
      label: clean,
      kind: 'Model',
      meta: 'Gateway model'
    });
  }

  return { providerGroups, modelCombos };
}
