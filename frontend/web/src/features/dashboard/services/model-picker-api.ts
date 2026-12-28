import {
  apiRequest,
  formatApiError,
  type ComboItem,
  type ProviderConnection,
  type ProviderNode
} from '../../../lib/api-client.ts';
import { API_ROUTES } from '../../../lib/routes.ts';

export async function fetchModelPickerCatalog(): Promise<{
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
