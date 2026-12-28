import type { ProxyPool } from '../../../lib/api-client.ts';
import type { ProxyPoolPayload } from '../services/proxy-pools-api.ts';

/** Pending key for the pool form save (create or update). */
export const SAVE_POOL_KEY = 'save:pool';

/** Pending key for one proxy pool row. */
export function proxyPoolKey(id: string): string {
  return `pool:${id}`;
}

/** Pending key for one pool's Test run. A sub-key of the row key, so it locks the row and shows a spinner on Test only. */
export function proxyPoolTestKey(id: string): string {
  return `${proxyPoolKey(id)}:test`;
}

/** Pending key for deleting one pool. A sub-key of the row key, so it locks the row and shows a spinner on Delete only. */
export function proxyPoolDeleteKey(id: string): string {
  return `${proxyPoolKey(id)}:delete`;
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
