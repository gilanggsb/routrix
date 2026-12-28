import type { ProxyPool } from '../../../lib/api-client';
import type { ProxyPoolPayload } from '../services/proxy-pools-api';

/** Pending-action key for one pool's Test run. Used by the runner and the table. */
export function proxyPoolTestKey(id: string): string {
  return `test:pool:${id}`;
}

export const DEFAULT_PROXY_URL = 'https://proxy.example.com:8443';

export interface ProxyPoolDraft {
  id: string;
  proxyUrl: string;
  password: string;
  testStatus: string;
  isActive: boolean;
}

/** Build form draft state from an existing proxy pool or defaults. */
export function poolDraftFromModel(editing: ProxyPool | null): ProxyPoolDraft {
  if (!editing) {
    return {
      id: '',
      proxyUrl: DEFAULT_PROXY_URL,
      password: '',
      testStatus: '',
      isActive: true
    };
  }
  return {
    id: editing.id,
    proxyUrl: typeof editing.data.proxyUrl === 'string' ? editing.data.proxyUrl : '',
    password: '',
    testStatus: editing.testStatus ?? '',
    isActive: editing.isActive
  };
}

/** Build trimmed API payload for proxy pool create/update, passing captured password explicitly. */
export function buildProxyPoolPayload(
  draft: ProxyPoolDraft,
  secretPassword: string
): ProxyPoolPayload {
  const data: Record<string, unknown> = { proxyUrl: draft.proxyUrl.trim() };
  const secret = secretPassword.trim();
  if (secret) data.password = secret;

  return {
    id: draft.id.trim(),
    isActive: draft.isActive,
    testStatus: draft.testStatus.trim() || null,
    data
  };
}
