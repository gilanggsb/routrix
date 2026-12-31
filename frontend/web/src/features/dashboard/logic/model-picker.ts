import type { ComboItem, ProviderConnection, ProviderNode } from '../../../lib/api-client';
import { buildProviderCatalog, extractProviderModelRows } from '../../providers/logic/providers-pure.ts';

export interface ModelPickerGroup {
  id: string;
  label: string;
  kind: 'combos' | 'provider';
  items: string[];
}

/** Match a model or combo ID against a search query supporting `-exclude`, `!exclude`, and `/regex/`. */
export function matchesModelPickerSearch(value: string, query: string): boolean {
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

/** Group combos and provider-scoped models for shared model selection modals. */
export function buildModelPickerCatalog(input: {
  combos: ReadonlyArray<ComboItem>;
  aliases: Record<string, string>;
  models: ReadonlyArray<string>;
  connections: ReadonlyArray<ProviderConnection>;
  nodes: ReadonlyArray<ProviderNode>;
  excludeComboName?: string;
}): ModelPickerGroup[] {
  const groups: ModelPickerGroup[] = [];
  const assigned = new Set<string>();
  const excludedLower = input.excludeComboName?.trim().toLowerCase() || '';

  const comboNames: string[] = [];
  for (const combo of input.combos) {
    const clean = combo.name.trim();
    if (!clean) continue;
    const lower = clean.toLowerCase();
    if (lower === excludedLower || assigned.has(lower)) continue;
    assigned.add(lower);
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

  const nonComboModels = input.models.filter((m) => {
    const lower = m.trim().toLowerCase();
    return lower !== excludedLower && !assigned.has(lower);
  });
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
    if (!clean || clean.toLowerCase() === excludedLower || assigned.has(clean.toLowerCase())) continue;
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

/** Filter model picker groups by search query and flatten visible items. */
export function filterModelPickerGroups(
  groups: ReadonlyArray<ModelPickerGroup>,
  query: string
): { groups: ModelPickerGroup[]; visibleItems: string[] } {
  const filteredGroups: ModelPickerGroup[] = [];
  const visibleItems: string[] = [];

  for (const group of groups) {
    const items = group.items.filter((item) => matchesModelPickerSearch(item, query));
    if (items.length === 0) continue;
    filteredGroups.push({ ...group, items });
    visibleItems.push(...items);
  }
  return { groups: filteredGroups, visibleItems };
}

/** Return the IDs of the first `initialCount` groups to expand by default in ModelPickerModal. */
export function defaultExpandedPickerGroups(
  groups: ReadonlyArray<Pick<ModelPickerGroup, 'id'>>,
  initialCount = 2
): string[] {
  const limit = Math.max(0, initialCount);
  return groups.slice(0, limit).map((group) => group.id);
}

/** Toggle a single group ID in an expanded-group list without mutating the input array. */
export function toggleExpandedGroup(
  expanded: ReadonlyArray<string>,
  groupId: string
): string[] {
  return expanded.includes(groupId)
    ? expanded.filter((id) => id !== groupId)
    : [...expanded, groupId];
}
