import type { ProviderConnection, ProviderNode, StoredTest } from '../../../lib/api-client';
import type { ProviderConnectionPayload, ProviderNodePayload } from '../services/providers-api';
import {
  BUILTIN_PROVIDER_DEFS,
  type BuiltinProviderDef,
  type ProviderCategory
} from './builtin-providers.ts';

export { BUILTIN_PROVIDER_DEFS, type BuiltinProviderDef, type ProviderCategory };

export interface ConnectionDraft {
  id: string;
  provider: string;
  authType: string;
  name: string;
  prefix: string;
  baseUrl: string;
  proxyUrl: string;
  apiKey: string;
  priority: number;
  isActive: boolean;
  headers: HeaderRow[];
}

/** A custom upstream header. The value may refer to a variable as `{{NAME}}`. */
export interface ConnectionHeader {
  name: string;
  value: string;
}

/** One row of the headers editor. `secret` rows pick a variable instead of typing a value. */
export interface HeaderRow extends ConnectionHeader {
  secret: boolean;
}

export interface NodeDraft {
  id: string;
  type: string;
  name: string;
  prefix: string;
  baseUrl: string;
  proxyUrl: string;
}

export type ProviderStatusFilter = 'all' | 'connected' | 'disabled' | 'empty';

export interface ProviderStatsSummary {
  connectedCount: number;
  disabledCount: number;
  totalCount: number;
  allDisabled: boolean;
}

export interface ProviderCardItem {
  id: string;
  name: string;
  kind: 'custom' | 'builtin';
  category: ProviderCategory;
  subtitle: string;
  badgeLabel: string;
  shortCode: string;
  iconId: string;
  color: string;
  priority: number;
  prefix: string;
  defaultBaseUrl: string;
  node: ProviderNode | null;
  connections: ProviderConnection[];
  stats: ProviderStatsSummary;
}

export interface ProviderModelRow {
  id: string;
  fullModel: string;
  aliasKey: string | null;
  aliasBadge: string | null;
  source: 'alias' | 'custom';
}

/** Generate a unique entity ID with a stable readable prefix. */
export function generateUniqueEntityId(prefix: string): string {
  const cleanPrefix = prefix.trim() || 'item';
  const uuid =
    typeof globalThis.crypto?.randomUUID === 'function'
      ? globalThis.crypto.randomUUID()
      : `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 10)}`;
  return `${cleanPrefix}-${uuid}`;
}

/** Build form draft state from an existing provider connection or defaults. */
export function connectionDraftFromModel(
  editing: ProviderConnection | null,
  defaults?: { provider?: string; baseUrl?: string }
): ConnectionDraft {
  if (!editing) {
    const provider = defaults?.provider?.trim() || 'openai';
    const matchedDef = BUILTIN_PROVIDER_DEFS.find((def) => def.id === provider);
    return {
      id: generateUniqueEntityId('conn'),
      provider,
      authType: 'apikey',
      name: '',
      prefix: '',
      baseUrl: defaults?.baseUrl?.trim() || matchedDef?.defaultBaseUrl || 'https://api.openai.com/v1',
      proxyUrl: '',
      apiKey: '',
      priority: 1,
      isActive: true,
      headers: []
    };
  }
  return {
    id: editing.id,
    provider: editing.provider,
    authType: editing.authType,
    name: editing.name,
    prefix: '',
    baseUrl: typeof editing.data.baseUrl === 'string' ? editing.data.baseUrl : '',
    proxyUrl: typeof editing.data.proxyUrl === 'string' ? editing.data.proxyUrl : '',
    apiKey: '',
    priority: editing.priority,
    isActive: editing.isActive,
    headers: storedHeaders(editing.data).map((header) => ({
      ...header,
      secret: /^\{\{[A-Z][A-Z0-9_]{0,63}\}\}$/.test(header.value)
    }))
  };
}

/** Build validation payload for testing a connection draft in the modal before or after saving. */
export function buildDraftConnectionValidationPayload(
  editing: ProviderConnection | null,
  draft: Pick<ConnectionDraft, 'baseUrl'> & { headers?: HeaderRow[] },
  secretApiKey: string
): { connectionId?: string; baseUrl?: string; apiKey?: string; headers?: ConnectionHeader[] } {
  const secret = secretApiKey.trim();
  const baseUrl = draft.baseUrl.trim();
  const existingBaseUrl =
    editing && typeof editing.data.baseUrl === 'string' ? editing.data.baseUrl.trim() : '';

  if (editing && !secret && baseUrl === existingBaseUrl) {
    // Unchanged headers stay out, so the server uses the stored ones without a password.
    const headers = draft.headers && buildHeaders(draft.headers);
    const changed =
      headers && JSON.stringify(headers) !== JSON.stringify(storedHeaders(editing.data));
    return { connectionId: editing.id, ...(changed ? { headers } : {}) };
  }
  const headers = buildHeaders(draft.headers ?? []);

  return {
    baseUrl,
    ...(secret ? { apiKey: secret } : {}),
    ...(headers.length ? { headers } : {})
  };
}

export const MAX_CONNECTION_HEADERS = 20;

/** Headers that Routrix or the HTTP client sets itself. */
const RESERVED_HEADER_NAMES = [
  'authorization',
  'x-api-key',
  'anthropic-version',
  'host',
  'content-length',
  'content-type',
  'transfer-encoding'
];

/** True when the name looks like it carries a secret, so the value must be a variable. */
export function isSensitiveHeaderName(name: string): boolean {
  const lower = name.trim().toLowerCase();
  return (
    lower.startsWith('x-routrix-') || /token|secret|password|api-key|apikey|authorization|cookie/.test(lower)
  );
}

export function hasHeaderRef(value: string): boolean {
  return /\{\{[A-Z][A-Z0-9_]{0,63}\}\}/.test(value);
}

function storedHeaders(data: Record<string, unknown>): ConnectionHeader[] {
  if (!Array.isArray(data.headers)) return [];
  return data.headers
    .filter((item) => typeof item?.name === 'string' && typeof item?.value === 'string')
    .map(({ name, value }) => ({ name, value }));
}

/** The headers to send. Rows that are fully blank are dropped. */
export function buildHeaders(rows: ReadonlyArray<HeaderRow>): ConnectionHeader[] {
  return rows
    .map(({ name, value }) => ({ name: name.trim(), value }))
    .filter((header) => header.name || header.value);
}

/** The field error of one header row, or '' when the row is valid or still blank. */
export function headerRowError(rows: ReadonlyArray<HeaderRow>, index: number): string {
  const name = rows[index].name.trim();
  const { value } = rows[index];
  if (!name && !value) return '';
  if (!name) return 'Enter a header name.';
  const lower = name.toLowerCase();
  if (RESERVED_HEADER_NAMES.includes(lower)) return `${name} is reserved and cannot be set.`;
  if (!/^[!#$%&'*+.^_`|~0-9A-Za-z-]+$/.test(name)) return 'This is not a valid header name.';
  if (rows.some((row, i) => i < index && row.name.trim().toLowerCase() === lower)) {
    return `${name} is already in the list.`;
  }
  if (isSensitiveHeaderName(name) && !hasHeaderRef(value)) {
    return 'This name looks sensitive. Pick a variable.';
  }
  if (!value) return rows[index].secret ? 'Pick a variable.' : 'Enter a value.';
  return '';
}

/** Build trimmed API payload for provider connection create/update, passing captured secret explicitly. */
export function buildConnectionPayload(
  draft: ConnectionDraft,
  secretApiKey: string,
  options?: { includePrefix?: boolean }
): ProviderConnectionPayload {
  const data: Record<string, unknown> = { baseUrl: draft.baseUrl.trim() };
  const proxyUrl = draft.proxyUrl.trim();
  if (proxyUrl) data.proxyUrl = proxyUrl;
  const secret = secretApiKey.trim();
  if (secret) data.apiKey = secret;
  const headers = buildHeaders(draft.headers);
  if (headers.length) data.headers = headers;

  const includePrefix = options?.includePrefix ?? true;
  const prefix = includePrefix ? draft.prefix.trim() : '';

  return {
    id: draft.id.trim(),
    provider: draft.provider.trim(),
    authType: draft.authType.trim(),
    name: draft.name.trim(),
    priority: Number(draft.priority) || 1,
    isActive: draft.isActive,
    ...(prefix ? { prefix } : {}),
    data
  };
}

/** Build form draft state from an existing provider node or defaults. */
export function nodeDraftFromModel(
  editing: ProviderNode | null,
  defaultType: 'openai-compatible' | 'anthropic-compatible' = 'openai-compatible'
): NodeDraft {
  if (!editing) {
    const idPrefix =
      defaultType === 'anthropic-compatible' ? 'anthropic-compatible' : 'openai-compatible-chat';
    return {
      id: generateUniqueEntityId(idPrefix),
      type: defaultType,
      name: '',
      prefix: '',
      baseUrl:
        defaultType === 'anthropic-compatible'
          ? 'https://api.anthropic.com/v1'
          : 'https://api.openai.com/v1',
      proxyUrl: ''
    };
  }
  return {
    id: editing.id,
    type: editing.type,
    name: editing.name,
    prefix: typeof editing.data.prefix === 'string' ? editing.data.prefix : '',
    baseUrl: typeof editing.data.baseUrl === 'string' ? editing.data.baseUrl : '',
    proxyUrl: typeof editing.data.proxyUrl === 'string' ? editing.data.proxyUrl : ''
  };
}

/** Build trimmed API payload for provider node create/update. */
export function buildNodePayload(draft: NodeDraft): ProviderNodePayload {
  const data: Record<string, unknown> = { baseUrl: draft.baseUrl.trim() };
  const prefix = draft.prefix.trim();
  if (prefix) data.prefix = prefix;
  const proxyUrl = draft.proxyUrl.trim();
  if (proxyUrl) data.proxyUrl = proxyUrl;

  return {
    id: draft.id.trim(),
    type: draft.type.trim(),
    name: draft.name.trim(),
    data
  };
}

/** Compute active/disabled connection stats for a provider card. */
export function summarizeProviderStats(connections: ReadonlyArray<ProviderConnection>): ProviderStatsSummary {
  const totalCount = connections.length;
  const connectedCount = connections.filter((conn) => conn.isActive).length;
  const disabledCount = totalCount - connectedCount;
  return {
    connectedCount,
    disabledCount,
    totalCount,
    allDisabled: totalCount > 0 && connectedCount === 0
  };
}

/** Resolve default base URL when switching the selected provider in the create-connection form. */
export function resolveBaseUrlForProviderChange(
  previousProviderId: string,
  nextProviderId: string,
  currentBaseUrl: string,
  customNodeBaseUrls?: ReadonlyMap<string, string>
): string {
  const defaultFor = (id: string): string =>
    customNodeBaseUrls?.get(id)?.trim() ||
    BUILTIN_PROVIDER_DEFS.find((def) => def.id === id)?.defaultBaseUrl ||
    'https://api.openai.com/v1';

  const trimmed = currentBaseUrl.trim();
  const prevDefault = defaultFor(previousProviderId);
  if (!trimmed || trimmed === prevDefault) {
    return defaultFor(nextProviderId);
  }
  return currentBaseUrl;
}

function customNodeMeta(node: ProviderNode): {
  subtitle: string;
  badgeLabel: string;
  shortCode: string;
  iconId: string;
  color: string;
} {
  if (node.type === 'anthropic-compatible') {
    return {
      subtitle: 'Anthropic Compatible',
      badgeLabel: 'Messages',
      shortCode: 'AC',
      iconId: 'anthropic-m',
      color: '#D97757'
    };
  }
  const apiType = typeof node.data.apiType === 'string' ? node.data.apiType : '';
  const isResponses = apiType === 'responses';
  return {
    subtitle: 'OpenAI Compatible',
    badgeLabel: isResponses ? 'Responses' : 'Chat',
    shortCode: 'OC',
    iconId: isResponses ? 'oai-r' : 'oai-cc',
    color: '#10A37F'
  };
}

function extractConnectionPrefix(conns: ReadonlyArray<ProviderConnection>): string {
  for (const conn of conns) {
    if (typeof conn.data.prefix === 'string' && conn.data.prefix.trim()) {
      return conn.data.prefix.trim();
    }
    const specific = conn.data.providerSpecificData;
    if (
      specific &&
      typeof specific === 'object' &&
      'prefix' in specific &&
      typeof (specific as { prefix?: unknown }).prefix === 'string'
    ) {
      const val = (specific as { prefix: string }).prefix.trim();
      if (val) return val;
    }
  }
  return '';
}

export interface ProviderCatalog {
  customCards: ProviderCardItem[];
  builtinCards: ProviderCardItem[];
  freeTierCards: ProviderCardItem[];
  apiKeyCards: ProviderCardItem[];
}

function sortProviderCards(cards: ReadonlyArray<ProviderCardItem>): ProviderCardItem[] {
  return [...cards].sort((a, b) => {
    const aConn = a.stats.connectedCount > 0 ? 1 : 0;
    const bConn = b.stats.connectedCount > 0 ? 1 : 0;
    if (aConn !== bConn) return bConn - aConn;
    if (a.priority !== b.priority) return a.priority - b.priority;
    return a.name.localeCompare(b.name);
  });
}

/** Group provider connections and custom nodes into 9router-style Custom + Free Tier + API Key provider cards. */
export function buildProviderCatalog(
  connections: ReadonlyArray<ProviderConnection>,
  nodes: ReadonlyArray<ProviderNode>,
  prefixes: Readonly<Record<string, string>> = {}
): ProviderCatalog {
  const nodeIds = new Set(nodes.map((node) => node.id));
  const byProvider = new Map<string, ProviderConnection[]>();

  for (const conn of connections) {
    const existing = byProvider.get(conn.provider);
    if (existing) existing.push(conn);
    else byProvider.set(conn.provider, [conn]);
  }

  for (const list of byProvider.values()) {
    list.sort((a, b) => (a.priority - b.priority) || a.name.localeCompare(b.name));
  }

  const customCards: ProviderCardItem[] = nodes.map((node, index) => {
    const meta = customNodeMeta(node);
    const nodeConns = byProvider.get(node.id) ?? [];
    const baseUrl = typeof node.data.baseUrl === 'string' ? node.data.baseUrl : '';
    const nodePrefix =
      typeof node.data.prefix === 'string' && node.data.prefix.trim()
        ? node.data.prefix.trim()
        : extractConnectionPrefix(nodeConns);
    return {
      id: node.id,
      name: node.name || node.id,
      kind: 'custom',
      category: 'apikey',
      subtitle: meta.subtitle,
      badgeLabel: meta.badgeLabel,
      shortCode: meta.shortCode,
      iconId: meta.iconId,
      color: meta.color,
      priority: index,
      prefix: nodePrefix,
      defaultBaseUrl: baseUrl || 'https://api.openai.com/v1',
      node,
      connections: nodeConns,
      stats: summarizeProviderStats(nodeConns)
    };
  });

  const seenBuiltinIds = new Set<string>();
  const builtinCards: ProviderCardItem[] = BUILTIN_PROVIDER_DEFS.map((def) => {
    seenBuiltinIds.add(def.id);
    const providerConns = byProvider.get(def.id) ?? [];
    return {
      id: def.id,
      name: def.name,
      kind: 'builtin',
      category: def.category,
      subtitle: def.subtitle,
      badgeLabel: def.badgeLabel,
      shortCode: def.shortCode,
      iconId: def.iconId,
      color: def.color,
      priority: def.priority,
      prefix: prefixes[def.id] ?? extractConnectionPrefix(providerConns),
      defaultBaseUrl: def.defaultBaseUrl,
      node: null,
      connections: providerConns,
      stats: summarizeProviderStats(providerConns)
    };
  });

  // Preserve connections whose provider ID is neither a registered node nor a built-in preset.
  for (const [providerId, providerConns] of byProvider.entries()) {
    if (nodeIds.has(providerId) || seenBuiltinIds.has(providerId)) continue;
    const firstUrl = providerConns.find((c) => typeof c.data.baseUrl === 'string')?.data.baseUrl;
    builtinCards.push({
      id: providerId,
      name: providerId,
      kind: 'builtin',
      category: 'apikey',
      subtitle: 'Configured Provider',
      badgeLabel: 'Custom ID',
      shortCode: providerId.slice(0, 2).toUpperCase() || 'PR',
      iconId: providerId,
      color: '',
      priority: 999,
      prefix: prefixes[providerId] ?? extractConnectionPrefix(providerConns),
      defaultBaseUrl: typeof firstUrl === 'string' ? firstUrl : 'https://api.openai.com/v1',
      node: null,
      connections: providerConns,
      stats: summarizeProviderStats(providerConns)
    });
  }

  const freeTierCards = sortProviderCards(
    builtinCards.filter((card) => card.category === 'free-tier')
  );
  const apiKeyCards = sortProviderCards(
    builtinCards.filter((card) => card.category === 'apikey')
  );

  return { customCards, builtinCards, freeTierCards, apiKeyCards };
}

/** Filter provider cards by search query and connection status. */
export function filterProviderCards(
  cards: ReadonlyArray<ProviderCardItem>,
  query: string,
  statusFilter: ProviderStatusFilter
): ProviderCardItem[] {
  const needle = query.trim().toLowerCase();
  return cards.filter((card) => {
    if (statusFilter === 'connected' && card.stats.connectedCount === 0) return false;
    if (statusFilter === 'disabled' && !card.stats.allDisabled) return false;
    if (statusFilter === 'empty' && card.stats.totalCount > 0) return false;
    if (!needle) return true;

    if (
      card.name.toLowerCase().includes(needle) ||
      card.id.toLowerCase().includes(needle) ||
      card.subtitle.toLowerCase().includes(needle) ||
      card.defaultBaseUrl.toLowerCase().includes(needle)
    ) {
      return true;
    }
    return card.connections.some(
      (conn) => conn.name.toLowerCase().includes(needle) || conn.id.toLowerCase().includes(needle)
    );
  });
}

const PROVIDER_PREFIX_REGEX = /^[A-Za-z0-9][A-Za-z0-9._-]{0,63}$/;
const GENERIC_PREFIX_WORDS = new Set([
  'router',
  'api',
  'proxy',
  'gateway',
  'cloud',
  'ai',
  'node',
  'provider',
  'compatible',
  'service',
  'server'
]);

/** True when `prefix` matches the server's allowed model prefix syntax. */
export function isValidProviderPrefix(prefix: string): boolean {
  return PROVIDER_PREFIX_REGEX.test(prefix.trim());
}

/** True when a provider card already has an explicit stored prefix rather than falling back to its ID. */
export function hasExplicitPrefix(card: Pick<ProviderCardItem, 'prefix'>): boolean {
  return card.prefix.trim().length > 0;
}

/** Build a short, readable prefix from a display name by skipping generic words (mirrors server). */
export function suggestAutoPrefixBase(name: string, fallback = 'node'): string {
  const tokens = name
    .split(/[^A-Za-z0-9]+/)
    .filter((part) => part.length > 0)
    .map((part) => part.toLowerCase());
  const filtered = tokens.filter((token) => !GENERIC_PREFIX_WORDS.has(token));
  const kept = filtered.length > 0 ? filtered : tokens;

  let candidate: string;
  if (kept.length === 0) {
    candidate = fallback.toLowerCase();
  } else if (kept.length === 1) {
    candidate = kept[0].slice(0, 12);
  } else {
    candidate = `${kept[0].slice(0, 10)}-${kept[kept.length - 1].slice(0, 4)}`;
  }

  const trimmed = candidate.replace(/^[._-]+|[._-]+$/g, '');
  return isValidProviderPrefix(trimmed) ? trimmed : fallback.toLowerCase();
}

/** Build a short auto-prefix that does not collide case-insensitively with `takenPrefixes`. */
export function suggestUniqueAutoPrefix(
  name: string,
  takenPrefixes: Iterable<string>,
  fallback = 'node'
): string {
  const taken = new Set<string>();
  for (const item of takenPrefixes) {
    const clean = item.trim().toLowerCase();
    if (clean) taken.add(clean);
  }
  const base = suggestAutoPrefixBase(name, fallback);
  if (!taken.has(base.toLowerCase())) return base;

  for (let index = 2; index < 10_000; index += 1) {
    const suffix = `-${index}`;
    const maxHead = Math.max(1, 64 - suffix.length);
    const cleanHead = base.slice(0, maxHead).replace(/[._-]+$/g, '');
    const candidate = `${cleanHead}${suffix}`;
    if (isValidProviderPrefix(candidate) && !taken.has(candidate.toLowerCase())) {
      return candidate;
    }
  }
  return base;
}

/** Resolve routing prefix for a provider card (node/connection prefix or fallback provider ID). */
export function resolveProviderModelPrefix(card: Pick<ProviderCardItem, 'id' | 'prefix'>): string {
  return card.prefix.trim() || card.id.trim();
}

/** Normalize raw model input against a provider routing prefix without double-prefixing. */
export function normalizeProviderModelIds(
  prefix: string,
  rawModelInput: string
): { modelId: string; fullModel: string } {
  const cleanPrefix = prefix.trim();
  const cleanInput = rawModelInput.trim();
  if (!cleanInput) return { modelId: '', fullModel: '' };
  if (!cleanPrefix) return { modelId: cleanInput, fullModel: cleanInput };

  const prefixSlash = `${cleanPrefix}/`;
  if (cleanInput.toLowerCase().startsWith(prefixSlash.toLowerCase())) {
    const stripped = cleanInput.slice(prefixSlash.length).trim();
    return {
      modelId: stripped || cleanInput,
      fullModel: `${cleanPrefix}/${stripped || cleanInput}`
    };
  }
  return {
    modelId: cleanInput,
    fullModel: `${cleanPrefix}/${cleanInput}`
  };
}

function matchScopedModel(value: string, prefixes: ReadonlyArray<string>): { prefix: string; modelId: string } | null {
  const trimmed = value.trim();
  const lower = trimmed.toLowerCase();
  for (const prefix of prefixes) {
    if (!prefix) continue;
    const marker = `${prefix.toLowerCase()}/`;
    if (lower.startsWith(marker)) {
      const rest = trimmed.slice(marker.length).trim();
      if (rest) return { prefix, modelId: rest };
    }
  }
  return null;
}

/** Extract provider-scoped model rows from saved aliases and available models. */
export function extractProviderModelRows(
  card: Pick<ProviderCardItem, 'id' | 'prefix'>,
  aliases: Record<string, string>,
  availableModels: ReadonlyArray<string>
): ProviderModelRow[] {
  const primaryPrefix = resolveProviderModelPrefix(card);
  const candidatePrefixes = primaryPrefix.toLowerCase() === card.id.toLowerCase()
    ? [primaryPrefix]
    : [primaryPrefix, card.id];

  const rows: ProviderModelRow[] = [];
  const seenFull = new Set<string>();

  for (const [aliasKey, targetModel] of Object.entries(aliases)) {
    const matchedTarget = matchScopedModel(targetModel, candidatePrefixes);
    const matchedAlias = matchScopedModel(aliasKey, candidatePrefixes);
    if (!matchedTarget && !matchedAlias) continue;

    const modelId = matchedTarget?.modelId ?? matchedAlias?.modelId ?? targetModel;
    const fullModel = matchedTarget ? targetModel.trim() : `${primaryPrefix}/${modelId}`;
    const keyLower = fullModel.toLowerCase();
    if (seenFull.has(keyLower)) continue;
    seenFull.add(keyLower);

    rows.push({
      id: modelId,
      fullModel,
      aliasKey,
      aliasBadge: aliasKey !== fullModel ? aliasKey : null,
      source: 'alias'
    });
  }

  for (const model of availableModels) {
    const matched = matchScopedModel(model, candidatePrefixes);
    if (!matched) continue;
    const fullModel = model.trim();
    const keyLower = fullModel.toLowerCase();
    if (seenFull.has(keyLower)) continue;
    seenFull.add(keyLower);

    rows.push({
      id: matched.modelId,
      fullModel,
      aliasKey: null,
      aliasBadge: null,
      source: 'custom'
    });
  }

  return rows.sort((a, b) => a.id.localeCompare(b.id));
}

/** Parse model IDs from upstream `/models` payload shapes (`{ models }`, `{ data }`, or array). */
export function parseFetchedModelIds(payload: unknown): string[] {
  let rawList: unknown[] = [];
  if (Array.isArray(payload)) {
    rawList = payload;
  } else if (payload && typeof payload === 'object') {
    const obj = payload as Record<string, unknown>;
    if (Array.isArray(obj.models)) rawList = obj.models;
    else if (Array.isArray(obj.data)) rawList = obj.data;
    else if (Array.isArray(obj.results)) rawList = obj.results;
  }

  const seen = new Set<string>();
  const ids: string[] = [];
  for (const item of rawList) {
    let rawId = '';
    if (typeof item === 'string') {
      rawId = item;
    } else if (item && typeof item === 'object') {
      const rec = item as Record<string, unknown>;
      const candidate = rec.id ?? rec.name ?? rec.model;
      if (typeof candidate === 'string') rawId = candidate;
    }
    const trimmed = rawId.trim();
    if (!trimmed) continue;
    const key = trimmed.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    ids.push(trimmed);
  }
  return ids;
}

/** Filter fetched upstream model IDs down to models not yet present for the provider. */
export function findNewImportedModelIds(
  existingRows: ReadonlyArray<ProviderModelRow>,
  fetchedIds: ReadonlyArray<string>,
  prefix: string
): Array<{ modelId: string; fullModel: string }> {
  const existingIds = new Set(existingRows.map((row) => row.id.toLowerCase()));
  const existingFull = new Set(existingRows.map((row) => row.fullModel.toLowerCase()));
  const additions: Array<{ modelId: string; fullModel: string }> = [];

  for (const raw of fetchedIds) {
    const normalized = normalizeProviderModelIds(prefix, raw);
    if (!normalized.modelId) continue;
    if (
      existingIds.has(normalized.modelId.toLowerCase()) ||
      existingFull.has(normalized.fullModel.toLowerCase())
    ) {
      continue;
    }
    existingIds.add(normalized.modelId.toLowerCase());
    existingFull.add(normalized.fullModel.toLowerCase());
    additions.push(normalized);
  }
  return additions;
}

/** Return `<baseUrl>/models` when a draft URL does not already end with `/models`. */
export function appendModelsPathIfEligible(baseUrl: string): string | null {
  const trimmed = baseUrl.trim().replace(/\/+$/, '');
  if (!trimmed || trimmed.toLowerCase().endsWith('/models')) return null;
  return `${trimmed}/models`;
}

/** Format a user-facing entity name, falling back to ID only when name is blank. */
export function formatProviderEntityName(id: string, name?: string | null): string {
  const trimmed = name?.trim();
  return trimmed || id;
}

/** Swap a connection up or down in order and return only items whose priority changed. */
export function computeReorderedConnectionPriorities(
  connections: ReadonlyArray<ProviderConnection>,
  connectionId: string,
  direction: 'up' | 'down'
): Array<{ connection: ProviderConnection; priority: number }> {
  const index = connections.findIndex((conn) => conn.id === connectionId);
  if (index < 0) return [];
  const targetIndex = direction === 'up' ? index - 1 : index + 1;
  if (targetIndex < 0 || targetIndex >= connections.length) return [];

  const reordered = [...connections];
  const [moved] = reordered.splice(index, 1);
  reordered.splice(targetIndex, 0, moved);

  const updates: Array<{ connection: ProviderConnection; priority: number }> = [];
  for (let i = 0; i < reordered.length; i += 1) {
    const nextPriority = i + 1;
    if (reordered[i].priority !== nextPriority) {
      updates.push({ connection: reordered[i], priority: nextPriority });
    }
  }
  return updates;
}

/** A typed variable name in the stored form: upper case, with _ for spaces and dashes. */
export function normalizeEnvVarName(name: string): string {
  return name.toUpperCase().replace(/[\s-]/g, '_');
}

/** The message for an invalid environment variable name, or '' when the name is valid. */
export function envVarNameError(name: string): string {
  if (!name) return 'Name is required.';
  if (name.length > 64) return 'Name must be 64 characters or fewer.';
  if (!/^[A-Z][A-Z0-9_]*$/.test(name)) {
    return 'Use A-Z, 0-9 and _ only, and start with a letter.';
  }
  return '';
}

export type EnvViewState = 'loading' | 'error' | 'empty' | 'list';

/** A loaded list stays on screen while it reloads or when a reload fails. */
export function envViewState(loading: boolean, error: string, count: number): EnvViewState {
  if (count > 0) return 'list';
  if (loading) return 'loading';
  return error ? 'error' : 'empty';
}

/** Why a variable cannot be deleted, with the names of the connections that use it. */
export function envInUseMessage(name: string, usedBy: ReadonlyArray<{ name: string }>): string {
  const users = usedBy.map((user) => user.name).join(', ') || 'a connection';
  return `${name} is used by ${users}. Remove it there first.`;
}

/** The result of the last test of a connection or node. */
export interface ConnectionTestResult {
  ok: boolean;
  message: string;
  testedAt?: string;
}

export type ConnectionTestResults = Readonly<Record<string, ConnectionTestResult>>;

export interface ConnectionStatus {
  tone: 'ok' | 'err' | 'off' | 'idle';
  text: string;
  /** The full error of a failed test, for the tooltip. */
  detail?: string;
}

/** The status dot of a connection row. A connection is healthy only after a test passed. */
export function connectionStatus(isActive: boolean, result?: ConnectionTestResult): ConnectionStatus {
  if (!isActive) return { tone: 'off', text: 'Paused' };
  if (!result) return { tone: 'idle', text: 'Not tested' };
  if (result.ok) return { tone: 'ok', text: 'Healthy' };
  const code = /HTTP (\d{3})\)\.$/.exec(result.message);
  return { tone: 'err', text: code ? `Failed · ${code[1]}` : 'Failed', detail: result.message };
}

/** A stored result in the form of a test run on this page. */
export function storedTestResult(test: StoredTest): ConnectionTestResult {
  // `connectionStatus` reads the code from the end of the message.
  const message = test.ok ? '' : test.status ? `Check failed (HTTP ${test.status}).` : test.error;
  return { ok: test.ok, message, testedAt: test.testedAt };
}

export function storedConnectionTests(
  connections: ReadonlyArray<ProviderConnection>
): Record<string, ConnectionTestResult> {
  return Object.fromEntries(
    connections.flatMap((conn) =>
      conn.lastTest ? [[conn.id, storedTestResult(conn.lastTest)]] : []
    )
  );
}

/** The most recent stored test of the node or one of its connections. */
export function latestStoredTest(
  card: Pick<ProviderCardItem, 'node' | 'connections'>
): ConnectionTestResult | undefined {
  let latest: StoredTest | undefined;
  for (const test of [card.node?.lastTest, ...card.connections.map((conn) => conn.lastTest)]) {
    if (test && (!latest || Date.parse(test.testedAt) > Date.parse(latest.testedAt))) latest = test;
  }
  return latest && storedTestResult(latest);
}

function testAge(testedAt: string, now: number): string {
  const minutes = Math.floor((now - Date.parse(testedAt)) / 60_000);
  if (!(minutes >= 1)) return 'just now';
  if (minutes < 60) return `${minutes} m ago`;
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? `${hours} h ago` : `${Math.floor(hours / 24)} d ago`;
}

/** The "Last test" fact of the provider header. */
export function providerLastTest(
  result?: ConnectionTestResult,
  now = Date.now()
): ConnectionStatus {
  const status = connectionStatus(true, result);
  const text = status.tone === 'ok' ? 'Passed' : status.text;
  const age = result?.testedAt ? ` · ${testAge(result.testedAt, now)}` : '';
  return { ...status, text: text + age };
}

/** A base URL without its scheme, for a narrow cell. */
export function displayBaseUrl(url: string): string {
  return url.replace(/^https?:\/\//i, '').replace(/\/+$/, '');
}

/** Short notes for a connection row: custom headers and proxy. */
export function connectionMeta(data: Record<string, unknown>): string[] {
  const notes: string[] = [];
  const count = storedHeaders(data).length;
  if (count) notes.push(`${count} header${count === 1 ? '' : 's'}`);
  if (typeof data.proxyUrl === 'string' && data.proxyUrl.trim()) notes.push('Proxy');
  return notes;
}

/** The badge of a provider list row. Null when nothing is wrong. */
export function providerProblem(
  card: Pick<ProviderCardItem, 'connections' | 'stats'>,
  results: ConnectionTestResults
): { tone: 'err' | 'warn'; text: string } | null {
  if (card.stats.totalCount === 0) return { tone: 'warn', text: 'Setup needed' };
  if (card.stats.allDisabled) return { tone: 'warn', text: 'Paused' };
  const errors = card.connections.filter(
    (conn) => conn.isActive && results[conn.id]?.ok === false
  ).length;
  return errors ? { tone: 'err', text: `${errors} error${errors === 1 ? '' : 's'}` } : null;
}

/** The status of a provider list row with no problem. */
export function providerHealth(
  card: Pick<ProviderCardItem, 'connections'>,
  results: ConnectionTestResults
): 'Healthy' | 'Not tested' {
  const passed = card.connections.some((conn) => conn.isActive && results[conn.id]?.ok);
  return passed ? 'Healthy' : 'Not tested';
}

/** The second line of a provider list row. */
export function providerHostLabel(
  card: Pick<ProviderCardItem, 'kind' | 'prefix' | 'defaultBaseUrl' | 'connections'>
): string {
  if (card.kind === 'custom' && card.prefix) return `node · ${card.prefix}/`;
  const stored = card.connections[0]?.data.baseUrl;
  const url = typeof stored === 'string' && stored ? stored : card.defaultBaseUrl;
  try {
    return new URL(url).host || url;
  } catch {
    return url;
  }
}

export interface ModelLastTest {
  ok: boolean;
  at: string;
  error: string;
}

/** What the server keeps about one routed model ID. */
export interface ModelMeta {
  capabilities: string[];
  family: string;
  lastTest: ModelLastTest | null;
}

export type ModelMetaMap = Readonly<Record<string, ModelMeta>>;

export const MODEL_CAPABILITIES = [
  { id: 'chat', label: 'Chat' },
  { id: 'reasoning', label: 'Reasoning' },
  { id: 'vision', label: 'Vision' },
  { id: 'audio', label: 'Audio' },
  { id: 'embedding', label: 'Embedding' }
] as const;

/** Known capabilities in display order. A model with none is shown as Chat. */
export function modelCapabilities(capabilities?: ReadonlyArray<string>) {
  const known = MODEL_CAPABILITIES.filter((item) => capabilities?.includes(item.id));
  return known.length ? known : [MODEL_CAPABILITIES[0]];
}

export interface ModelFilter {
  query: string;
  /** '' shows every family. */
  family: string;
  /** A row must have all of these. */
  capabilities: ReadonlyArray<string>;
}

const MODEL_FAMILY_ORDER: ReadonlyArray<string> = [
  'Claude',
  'GPT',
  'Gemini',
  'DeepSeek',
  'GLM',
  'Kimi',
  'Others'
];

function modelFamilyRank(family: string): number {
  if (family === 'Others') return MODEL_FAMILY_ORDER.length;
  const index = MODEL_FAMILY_ORDER.indexOf(family);
  return index >= 0 ? index : MODEL_FAMILY_ORDER.length - 1;
}

export function filterModelRows(
  rows: ReadonlyArray<ProviderModelRow>,
  meta: ModelMetaMap,
  filter: ModelFilter
): ProviderModelRow[] {
  const needle = filter.query.trim().toLowerCase();
  return rows.filter((row) => {
    const item = meta[row.fullModel];
    if (filter.family && (item?.family ?? 'Others') !== filter.family) return false;
    const owned: string[] = modelCapabilities(item?.capabilities).map((cap) => cap.id);
    if (!filter.capabilities.every((cap) => owned.includes(cap))) return false;
    return !needle || row.fullModel.toLowerCase().includes(needle);
  });
}

/** Families of the rows with their sizes in fixed display order, "Others" last. */
export function modelFamilies(
  rows: ReadonlyArray<ProviderModelRow>,
  meta: ModelMetaMap
): Array<{ family: string; count: number }> {
  const counts = new Map<string, number>();
  for (const row of rows) {
    const family = meta[row.fullModel]?.family ?? 'Others';
    counts.set(family, (counts.get(family) ?? 0) + 1);
  }
  return [...counts]
    .map(([family, count]) => ({ family, count }))
    .sort((a, b) => modelFamilyRank(a.family) - modelFamilyRank(b.family) || a.family.localeCompare(b.family));
}

export function lastTestStatus(
  test: ModelLastTest | null | undefined,
  now: number
): { tone: 'idle' | 'ok' | 'err'; text: string } {
  if (!test) return { tone: 'idle', text: 'Not tested' };
  if (!test.ok) return { tone: 'err', text: test.error || 'Failed' };
  const minutes = Math.floor((now - Date.parse(test.at)) / 60_000);
  if (!(minutes >= 1)) return { tone: 'ok', text: 'Passed just now' };
  if (minutes < 60) return { tone: 'ok', text: `Passed ${minutes} min ago` };
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return { tone: 'ok', text: `Passed ${hours} h ago` };
  return { tone: 'ok', text: `Passed ${Math.floor(hours / 24)} d ago` };
}

/** Test the models with a few in flight. After a stop, no further test starts. */
export async function runModelTests(
  models: ReadonlyArray<string>,
  options: {
    test: (model: string) => Promise<boolean>;
    stopped: () => boolean;
    onStart: (model: string) => void;
    onResult: (model: string, ok: boolean) => void;
    concurrency?: number;
  }
): Promise<void> {
  let next = 0;
  async function worker() {
    while (next < models.length && !options.stopped()) {
      const model = models[next++];
      options.onStart(model);
      options.onResult(model, await options.test(model).catch(() => false));
    }
  }
  await Promise.all(Array.from({ length: options.concurrency ?? 3 }, worker));
}

/** Capabilities of an upstream `/models` answer, keyed by lowercase model ID. */
export function parseFetchedCapabilities(payload: unknown): Map<string, string[]> {
  const list = (payload as { models?: unknown } | null)?.models;
  const found = new Map<string, string[]>();
  if (!Array.isArray(list)) return found;
  for (const item of list) {
    if (typeof item?.id === 'string' && Array.isArray(item.capabilities)) {
      found.set(item.id.trim().toLowerCase(), item.capabilities);
    }
  }
  return found;
}
