/**
 * Provider icon resolution under `/providers/<id>.png`.
 * Aliases related brand IDs and session-caches 404s so missing icons never spam requests.
 */

const SAFE_ICON_ID_PATTERN = /^[a-z0-9-]+$/;

const ICON_ALIASES: Readonly<Record<string, string>> = {
  'openai-compatible': 'oai-cc',
  'openai-compatible-chat': 'oai-cc',
  'openai-compatible-responses': 'oai-r',
  'openai-responses': 'oai-r',
  'anthropic-compatible': 'anthropic-m',
  'vercel-ai-gateway': 'vercel',
  'minimax-code': 'minimax',
  'minimax-code-global': 'minimax',
  'ollama-local': 'ollama'
};

const failedIds = new Set<string>();

function normalizeId(providerId: string): string {
  const normalized = providerId.trim().toLowerCase();
  if (!normalized || !SAFE_ICON_ID_PATTERN.test(normalized)) return '';
  return normalized;
}

/** Resolve sanitized icon file ID (after alias). Empty string if invalid or previously failed. */
export function resolveProviderIconId(providerId: string): string {
  const id = normalizeId(providerId);
  if (!id || failedIds.has(id)) return '';
  const aliased = ICON_ALIASES[id] ?? id;
  if (failedIds.has(aliased)) return '';
  return aliased;
}

/** Return `/providers/<id>.png` or `null` when invalid or previously failed this session. */
export function getProviderIconSrc(providerId: string): string | null {
  const id = resolveProviderIconId(providerId);
  return id ? `/providers/${id}.png` : null;
}

/** Record an icon load failure so subsequent mounts skip requesting the missing asset. */
export function markProviderIconMissing(providerId: string): void {
  const id = normalizeId(providerId);
  if (!id) return;
  failedIds.add(id);
  const aliased = ICON_ALIASES[id];
  if (aliased) failedIds.add(aliased);
}

/** Clear cached icon failures (intended for unit tests). */
export function resetMissingProviderIcons(): void {
  failedIds.clear();
}
