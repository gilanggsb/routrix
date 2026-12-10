import type { ProviderConnection, ProviderNode } from '../../../lib/api-client';
import type { ProviderConnectionPayload, ProviderNodePayload } from '../services/providers-api';

export interface ConnectionDraft {
  id: string;
  provider: string;
  authType: string;
  name: string;
  baseUrl: string;
  proxyUrl: string;
  apiKey: string;
  priority: number;
  isActive: boolean;
}

export interface NodeDraft {
  id: string;
  type: string;
  name: string;
  baseUrl: string;
  proxyUrl: string;
}

/** Build form draft state from an existing provider connection or defaults. */
export function connectionDraftFromModel(editing: ProviderConnection | null): ConnectionDraft {
  if (!editing) {
    return {
      id: '',
      provider: 'openai',
      authType: 'apikey',
      name: '',
      baseUrl: 'https://api.openai.com/v1',
      proxyUrl: '',
      apiKey: '',
      priority: 1,
      isActive: true
    };
  }
  return {
    id: editing.id,
    provider: editing.provider,
    authType: editing.authType,
    name: editing.name,
    baseUrl: typeof editing.data.baseUrl === 'string' ? editing.data.baseUrl : '',
    proxyUrl: typeof editing.data.proxyUrl === 'string' ? editing.data.proxyUrl : '',
    apiKey: '',
    priority: editing.priority,
    isActive: editing.isActive
  };
}

/** Build trimmed API payload for provider connection create/update, passing captured secret explicitly. */
export function buildConnectionPayload(
  draft: ConnectionDraft,
  secretApiKey: string
): ProviderConnectionPayload {
  const data: Record<string, unknown> = { baseUrl: draft.baseUrl.trim() };
  const proxyUrl = draft.proxyUrl.trim();
  if (proxyUrl) data.proxyUrl = proxyUrl;
  const secret = secretApiKey.trim();
  if (secret) data.apiKey = secret;

  return {
    id: draft.id.trim(),
    provider: draft.provider.trim(),
    authType: draft.authType.trim(),
    name: draft.name.trim(),
    priority: Number(draft.priority) || 1,
    isActive: draft.isActive,
    data
  };
}

/** Build form draft state from an existing provider node or defaults. */
export function nodeDraftFromModel(editing: ProviderNode | null): NodeDraft {
  if (!editing) {
    return {
      id: '',
      type: 'openai-compatible',
      name: '',
      baseUrl: 'https://api.openai.com/v1',
      proxyUrl: ''
    };
  }
  return {
    id: editing.id,
    type: editing.type,
    name: editing.name,
    baseUrl: typeof editing.data.baseUrl === 'string' ? editing.data.baseUrl : '',
    proxyUrl: typeof editing.data.proxyUrl === 'string' ? editing.data.proxyUrl : ''
  };
}

/** Build trimmed API payload for provider node create/update. */
export function buildNodePayload(draft: NodeDraft): ProviderNodePayload {
  const data: Record<string, unknown> = { baseUrl: draft.baseUrl.trim() };
  const proxyUrl = draft.proxyUrl.trim();
  if (proxyUrl) data.proxyUrl = proxyUrl;

  return {
    id: draft.id.trim(),
    type: draft.type.trim(),
    name: draft.name.trim(),
    data
  };
}
