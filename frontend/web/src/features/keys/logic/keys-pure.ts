import type { ApiKeyMeta, ComboItem, ProviderConnection, ProviderNode } from '../../../lib/api-client';
import {
  buildProviderCatalog,
  extractProviderModelRows,
  generateUniqueEntityId
} from '../../providers/logic/providers-pure.ts';
import type { CreateApiKeyPayload } from '../services/keys-api.ts';

export interface ApiKeyDraft {
  id: string;
  name: string;
  plaintextKey: string;
  isActive: boolean;
  accessRestricted: boolean;
  accessAllow: string;
}

export interface KeyAccessGroup {
  id: string;
  label: string;
  kind: 'combos' | 'provider';
  items: string[];
}

/** Generate a unique API key metadata ID. */
export function generateUniqueKeyId(): string {
  return generateUniqueEntityId('key');
}

/** Generate a cryptographically random `sk-...` client API key. */
export function generatePlaintextApiKey(): string {
  const bytes = new Uint8Array(18);
  if (typeof globalThis.crypto?.getRandomValues === 'function') {
    globalThis.crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < bytes.length; i += 1) {
      bytes[i] = Math.floor(Math.random() * 256);
    }
  }
  const hex = Array.from(bytes, (b) => b.toString(16).padStart(2, '0')).join('');
  return `sk-${hex.slice(0, 12)}-${hex.slice(12, 24)}-${hex.slice(24)}`;
}

/** Parse comma-separated or JSON array `accessAllow` string into deduplicated entries. */
export function parseAllowList(accessAllow: string | null | undefined): string[] {
  if (!accessAllow) return [];
  const trimmed = accessAllow.trim();
  if (!trimmed) return [];

  let rawItems: string[] = [];
  if (trimmed.startsWith('[')) {
    try {
      const parsed: unknown = JSON.parse(trimmed);
      if (Array.isArray(parsed)) {
        rawItems = parsed.filter((item): item is string => typeof item === 'string');
      }
    } catch {
      rawItems = trimmed.split(',');
    }
  } else {
    rawItems = trimmed.split(',');
  }

  const seen = new Set<string>();
  const result: string[] = [];
  for (const item of rawItems) {
    const clean = item.trim();
    if (!clean) continue;
    const key = clean.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    result.push(clean);
  }
  return result;
}

/** Serialize allowed entries back into backend `accessAllow` string (or null when empty). */
export function serializeAllowList(entries: ReadonlyArray<string>): string | null {
  const seen = new Set<string>();
  const clean: string[] = [];
  for (const entry of entries) {
    const trimmed = entry.trim();
    if (!trimmed) continue;
    const key = trimmed.toLowerCase();
    if (seen.has(key)) continue;
    seen.add(key);
    clean.push(trimmed);
  }
  return clean.length > 0 ? clean.join(',') : null;
}

/** Toggle a single entry inside an allow list (case-insensitive). */
export function toggleAllowEntry(entries: ReadonlyArray<string>, target: string): string[] {
  const clean = target.trim();
  if (!clean) return [...entries];
  const lower = clean.toLowerCase();
  const exists = entries.some((entry) => entry.toLowerCase() === lower);
  return exists
    ? entries.filter((entry) => entry.toLowerCase() !== lower)
    : [...entries, clean];
}

/** Format key `createdAt` timestamp for display. */
export function formatKeyCreatedDate(iso: string): string {
  const parsed = new Date(iso);
  if (Number.isNaN(parsed.getTime())) return iso || '-';
  return parsed.toLocaleDateString();
}

/** Match a model or combo ID against a search query supporting `-exclude`, `!exclude`, and `/regex/`. */
export function matchesKeyAccessSearch(value: string, query: string): boolean {
  const trimmed = query.trim();
  if (!trimmed) return true;

  const regexMatch = /^\/(.+)\/([a-z]*)$/i.exec(trimmed);
  if (regexMatch) {
    try {
      const flags = regexMatch[2].includes('i') ? regexMatch[2] : `${regexMatch[2]}i`;
      return new RegExp(regexMatch[1], flags).test(value);
    } catch {
      return value.toLowerCase().includes(trimmed.toLowerCase());
    }
  }

  const lowerValue = value.toLowerCase();
  const tokens = trimmed.split(/\s+/).filter(Boolean);
  for (const token of tokens) {
    if ((token.startsWith('-') || token.startsWith('!')) && token.length > 1) {
      const excluded = token.slice(1).toLowerCase();
      if (lowerValue.includes(excluded)) return false;
    } else if (!lowerValue.includes(token.toLowerCase())) {
      return false;
    }
  }
  return true;
}

/** Group combos and provider-scoped models for the `Allowed for "<key>"` picker modal. */
export function buildKeyAccessCatalog(input: {
  combos: ReadonlyArray<ComboItem>;
  aliases: Record<string, string>;
  models: ReadonlyArray<string>;
  connections: ReadonlyArray<ProviderConnection>;
  nodes: ReadonlyArray<ProviderNode>;
}): KeyAccessGroup[] {
  const groups: KeyAccessGroup[] = [];
  const assigned = new Set<string>();

  const comboNames: string[] = [];
  for (const combo of input.combos) {
    const clean = combo.name.trim();
    if (!clean || assigned.has(clean.toLowerCase())) continue;
    assigned.add(clean.toLowerCase());
    comboNames.push(clean);
  }
  if (comboNames.length > 0) {
    groups.push({
      id: 'combos',
      label: 'Combos',
      kind: 'combos',
      items: comboNames
    });
  }

  const nonComboModels = input.models.filter((m) => !assigned.has(m.trim().toLowerCase()));
  const catalog = buildProviderCatalog(input.connections, input.nodes);
  const allCards = [...catalog.customCards, ...catalog.builtinCards];

  for (const card of allCards) {
    const rows = extractProviderModelRows(card, input.aliases, nonComboModels);
    const items: string[] = [];
    for (const row of rows) {
      const lower = row.fullModel.toLowerCase();
      if (assigned.has(lower)) continue;
      assigned.add(lower);
      items.push(row.fullModel);
    }
    if (items.length > 0) {
      groups.push({
        id: card.id,
        label: card.name,
        kind: 'provider',
        items
      });
    }
  }

  const otherItems: string[] = [];
  for (const aliasKey of Object.keys(input.aliases)) {
    const clean = aliasKey.trim();
    if (!clean || assigned.has(clean.toLowerCase())) continue;
    assigned.add(clean.toLowerCase());
    otherItems.push(clean);
  }
  for (const model of nonComboModels) {
    const clean = model.trim();
    if (!clean || assigned.has(clean.toLowerCase())) continue;
    assigned.add(clean.toLowerCase());
    otherItems.push(clean);
  }
  if (otherItems.length > 0) {
    groups.push({
      id: 'other',
      label: 'Other Models & Aliases',
      kind: 'provider',
      items: otherItems.sort((a, b) => a.localeCompare(b))
    });
  }

  return groups;
}

/** Filter access picker groups by search query and flatten visible items. */
export function filterKeyAccessGroups(
  groups: ReadonlyArray<KeyAccessGroup>,
  query: string
): { groups: KeyAccessGroup[]; visibleItems: string[] } {
  const filteredGroups: KeyAccessGroup[] = [];
  const visibleItems: string[] = [];

  for (const group of groups) {
    const items = group.items.filter((item) => matchesKeyAccessSearch(item, query));
    if (items.length === 0) continue;
    filteredGroups.push({ ...group, items });
    visibleItems.push(...items);
  }
  return { groups: filteredGroups, visibleItems };
}

/** Build form draft state from existing API key metadata or defaults. */
export function keyDraftFromMeta(editing: ApiKeyMeta | null): ApiKeyDraft {
  if (!editing) {
    return {
      id: '',
      name: '',
      plaintextKey: '',
      isActive: true,
      accessRestricted: false,
      accessAllow: ''
    };
  }
  return {
    id: editing.id,
    name: editing.name,
    plaintextKey: '',
    isActive: editing.isActive,
    accessRestricted: editing.accessRestricted,
    accessAllow: editing.accessAllow ?? ''
  };
}

/** Build trimmed API payload for key creation/metadata update, passing captured plaintext secret explicitly. */
export function buildApiKeyPayload(
  draft: ApiKeyDraft,
  secretPlaintextKey: string
): CreateApiKeyPayload {
  const trimmedAllow = draft.accessAllow.trim();
  return {
    id: draft.id.trim(),
    name: draft.name.trim(),
    plaintextKey: secretPlaintextKey.trim(),
    isActive: draft.isActive,
    accessRestricted: draft.accessRestricted,
    accessAllow: trimmedAllow ? trimmedAllow : null
  };
}
