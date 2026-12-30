import type { ProviderConnection, UsageModelProviderDetail } from '../../../lib/api-client.ts';
import type { RecentRequestSnapshot, UsageLiveSnapshot } from '../../usage/logic/topology.ts';

export type OverviewModelDetail = Pick<UsageModelProviderDetail, 'model' | 'requestedModel'>;

export interface ProviderOverviewItem {
  provider: string;
  enabled: number;
  total: number;
}

export function providerOverview(
  connections: ReadonlyArray<Pick<ProviderConnection, 'provider' | 'isActive'>>
): ProviderOverviewItem[] {
  const grouped = new Map<string, ProviderOverviewItem>();
  for (const connection of connections) {
    const provider = connection.provider.trim();
    if (!provider) continue;
    const item = grouped.get(provider.toLowerCase()) ?? { provider, enabled: 0, total: 0 };
    item.total += 1;
    if (connection.isActive) item.enabled += 1;
    grouped.set(provider.toLowerCase(), item);
  }
  return [...grouped.values()].sort((a, b) => a.provider.localeCompare(b.provider));
}

export function displayRequestModel(
  requestedModel: string | null | undefined,
  model: string | null | undefined,
  details: ReadonlyArray<OverviewModelDetail> = []
): string {
  const requested = requestedModel?.trim() ?? '';
  const actual = model?.trim() ?? '';
  const known = details.find((item) => {
    const detailModel = typeof item.model === 'string' ? item.model.trim() : '';
    const detailRequested = typeof item.requestedModel === 'string' ? item.requestedModel.trim() : '';
    return detailModel === actual && (!requested || detailRequested === requested);
  }) ?? (requested ? details.find((item) => typeof item.requestedModel === 'string' && item.requestedModel.trim() === requested) : undefined);
  const resolved = typeof known?.model === 'string' ? known.model.trim() : actual;
  if (!resolved && !requested) return 'Unknown model';
  if (requested && resolved && requested !== resolved) return `${requested} → ${resolved}`;
  return resolved || requested;
}

export function normalizeProviderLabels(labels: Readonly<Record<string, unknown>>): Record<string, string> {
  return Object.fromEntries(Object.entries(labels).flatMap(([provider, label]) => {
    if (typeof provider !== 'string' || typeof label !== 'string') return [];
    const normalizedProvider = provider.trim().toLowerCase();
    const normalizedLabel = label.trim();
    return normalizedProvider && normalizedLabel ? [[normalizedProvider, normalizedLabel]] : [];
  }));
}

export function displayProvider(provider: string | null | undefined, labels: Readonly<Record<string, unknown>> = {}): string {
  const raw = typeof provider === 'string' ? provider.trim() : '';
  if (!raw) return 'Unknown provider';
  const label = normalizeProviderLabels(labels)[raw.toLowerCase()];
  if (label) return label;
  if (/^[0-9a-f]{8}-[0-9a-f-]{27,}$/i.test(raw)) return 'Unknown provider';
  return raw;
}

export function recentOverviewRequests<T extends RecentRequestSnapshot>(requests: ReadonlyArray<T>): T[] {
  return requests.slice(0, 5);
}

function hasOwn(object: Record<string, unknown>, key: string): boolean {
  return Object.prototype.hasOwnProperty.call(object, key);
}

function nullableString(object: Record<string, unknown>, key: string): boolean {
  return hasOwn(object, key) && (object[key] === null || typeof object[key] === 'string');
}

function finiteNumber(object: Record<string, unknown>, key: string): boolean {
  return hasOwn(object, key) && typeof object[key] === 'number' && Number.isFinite(object[key]);
}

function validActiveRequest(value: unknown): boolean {
  if (!value || typeof value !== 'object') return false;
  const item = value as Record<string, unknown>;
  return hasOwn(item, 'provider') && typeof item.provider === 'string' &&
    hasOwn(item, 'model') && typeof item.model === 'string' &&
    nullableString(item, 'requestedModel') && finiteNumber(item, 'startedAt');
}

function validRecentRequest(value: unknown): boolean {
  if (!value || typeof value !== 'object') return false;
  const item = value as Record<string, unknown>;
  return hasOwn(item, 'timestamp') && typeof item.timestamp === 'string' &&
    nullableString(item, 'provider') && nullableString(item, 'model') &&
    nullableString(item, 'requestedModel') && finiteNumber(item, 'promptTokens') &&
    finiteNumber(item, 'completionTokens') && finiteNumber(item, 'cachedTokens') &&
    finiteNumber(item, 'status');
}

/** Validate the complete server SSE snapshot before normalization; invalid data is never coerced. */
export function validateLiveSnapshot(value: unknown): value is UsageLiveSnapshot {
  if (!value || typeof value !== 'object') return false;
  const snapshot = value as Record<string, unknown>;
  return Array.isArray(snapshot.activeRequests) && snapshot.activeRequests.every(validActiveRequest) &&
    Array.isArray(snapshot.recentRequests) && snapshot.recentRequests.every(validRecentRequest) &&
    nullableString(snapshot, 'lastProvider') && nullableString(snapshot, 'errorProvider');
}
