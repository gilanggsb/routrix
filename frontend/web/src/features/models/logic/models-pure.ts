import type { ComboItem } from '../../../lib/api-client';
import { generateUniqueEntityId } from '../../providers/logic/providers-pure.ts';
import type { ComboPayload } from '../services/models-api.ts';

export const DEFAULT_ALIAS_TARGET = 'openai/gpt-4o';
export const DEFAULT_COMBO_MODELS = 'openai/gpt-4o, claude/claude-sonnet-4-20250514';
export const COMBO_NAME_REGEX = /^[a-zA-Z0-9_.\-]+$/;

export interface ComboDraft {
  id: string;
  name: string;
  kind: string;
  modelsText: string;
}

/** Validate combo name characters matching `9router` rule (`letters, numbers, -, _ and .`). */
export function validateComboName(name: string): string {
  const trimmed = name.trim();
  if (!trimmed) return 'Combo name is required.';
  if (!COMBO_NAME_REGEX.test(trimmed)) return 'Only letters, numbers, -, _ and . allowed';
  return '';
}

/** Format combo model entries as a comma-separated string for form editing. */
export function formatComboModels(models: unknown[]): string {
  return models.map((m) => (typeof m === 'string' ? m : JSON.stringify(m))).join(', ');
}

/** Extract normalized string model IDs from a `ComboItem.models` array. */
export function comboModelStrings(combo: Pick<ComboItem, 'models'>): string[] {
  return combo.models
    .map((m) => (typeof m === 'string' ? m.trim() : ''))
    .filter((m) => m.length > 0);
}

/** Parse comma-separated combo model input into trimmed non-empty model IDs. */
export function parseComboModels(text: string): string[] {
  return text
    .split(',')
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
}

/** Reorder an array of combo models from `fromIndex` to `toIndex`. */
export function moveComboModel(
  models: ReadonlyArray<string>,
  fromIndex: number,
  toIndex: number
): string[] {
  if (
    fromIndex === toIndex ||
    fromIndex < 0 ||
    toIndex < 0 ||
    fromIndex >= models.length ||
    toIndex >= models.length
  ) {
    return [...models];
  }
  const next = [...models];
  const [moved] = next.splice(fromIndex, 1);
  next.splice(toIndex, 0, moved);
  return next;
}

/** Filter combos by name or contained model IDs (case-insensitive). */
export function filterCombos(combos: ReadonlyArray<ComboItem>, query: string): ComboItem[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return [...combos];
  return combos.filter((combo) => {
    if (combo.name.toLowerCase().includes(needle)) return true;
    return comboModelStrings(combo).some((m) => m.toLowerCase().includes(needle));
  });
}

/** Build form draft state from an existing combo or defaults (auto-generating ID on create). */
export function comboDraftFromModel(editing: ComboItem | null): ComboDraft {
  if (!editing) {
    return {
      id: generateUniqueEntityId('combo'),
      name: '',
      kind: 'fallback',
      modelsText: DEFAULT_COMBO_MODELS
    };
  }
  return {
    id: editing.id,
    name: editing.name,
    kind: editing.kind,
    modelsText: formatComboModels(editing.models)
  };
}

/** Build trimmed API payload for combo create/update. */
export function buildComboPayload(draft: ComboDraft): ComboPayload {
  return {
    id: draft.id.trim(),
    name: draft.name.trim(),
    kind: draft.kind,
    models: parseComboModels(draft.modelsText)
  };
}

export interface AliasEntry {
  alias: string;
  target: string;
}

/** Convert backend `aliases` map into sorted alias entries, omitting self-mapped provider model rows. */
export function aliasEntriesFromRecord(aliases: Record<string, string>): AliasEntry[] {
  return Object.entries(aliases)
    .map(([alias, target]) => ({ alias: alias.trim(), target: target.trim() }))
    .filter(
      (entry) =>
        entry.alias.length > 0 &&
        entry.target.length > 0 &&
        entry.alias.toLowerCase() !== entry.target.toLowerCase()
    )
    .sort((a, b) => a.alias.localeCompare(b.alias));
}

/** Filter alias entries by alias name or target model (case-insensitive). */
export function filterAliases(entries: ReadonlyArray<AliasEntry>, query: string): AliasEntry[] {
  const needle = query.trim().toLowerCase();
  if (!needle) return [...entries];
  return entries.filter(
    (entry) =>
      entry.alias.toLowerCase().includes(needle) || entry.target.toLowerCase().includes(needle)
  );
}

/** Validate alias form inputs before saving. */
export function validateAliasDraft(alias: string, target: string): string {
  const cleanAlias = alias.trim();
  const cleanTarget = target.trim();
  if (!cleanAlias) return 'Alias name is required.';
  if (!cleanTarget) return 'Target model is required.';
  if (cleanAlias.toLowerCase() === cleanTarget.toLowerCase()) {
    return 'Alias and target model cannot be identical.';
  }
  return '';
}

export interface KnownModelSources {
  models: ReadonlyArray<string>;
  aliases: Record<string, string>;
  combos: ReadonlyArray<Pick<ComboItem, 'name'>>;
  customModels: ReadonlyArray<{ rawId: string; scopedId: string }>;
}

export interface ComboReference {
  id: string;
  name: string;
  matchedModels: string[];
}

export interface ModelReferences {
  aliases: AliasEntry[];
  combos: ComboReference[];
}

/** Build a case-insensitive set of all currently registered model, alias, combo, and custom IDs. */
export function buildKnownModelSet(sources: KnownModelSources): Set<string> {
  const known = new Set<string>();
  const add = (value: string | null | undefined) => {
    const clean = value?.trim().toLowerCase() ?? '';
    if (clean) known.add(clean);
  };
  for (const model of sources.models) add(model);
  for (const alias of Object.keys(sources.aliases)) add(alias);
  for (const combo of sources.combos) add(combo.name);
  for (const custom of sources.customModels) {
    add(custom.rawId);
    add(custom.scopedId);
  }
  return known;
}

/** Return true only when `knownModels` is populated and does not contain `modelId`. */
export function isModelMissing(modelId: string, knownModels: ReadonlySet<string>): boolean {
  const clean = modelId.trim().toLowerCase();
  if (!clean || knownModels.size === 0) return false;
  return !knownModels.has(clean);
}

function comboEntryModelId(entry: unknown): string {
  if (typeof entry === 'string') return entry.trim();
  if (entry && typeof entry === 'object' && 'model' in entry) {
    const value = (entry as { model?: unknown }).model;
    return typeof value === 'string' ? value.trim() : '';
  }
  return '';
}

/** Find aliases (multi-hop, cycle-safe) and combos that reference any of `targetIds`. */
export function findModelReferences(
  targetIds: ReadonlyArray<string>,
  aliases: Record<string, string>,
  combos: ReadonlyArray<Pick<ComboItem, 'id' | 'name' | 'models'>>
): ModelReferences {
  const affected = new Set(
    targetIds.map((id) => id.trim().toLowerCase()).filter((id) => id.length > 0)
  );
  if (affected.size === 0) return { aliases: [], combos: [] };

  const nonSelfAliases = aliasEntriesFromRecord(aliases);
  const matchedAliases: AliasEntry[] = [];
  let changed = true;
  while (changed) {
    changed = false;
    for (const entry of nonSelfAliases) {
      const aliasKey = entry.alias.toLowerCase();
      const targetKey = entry.target.toLowerCase();
      if (affected.has(aliasKey)) continue;
      if (affected.has(targetKey)) {
        affected.add(aliasKey);
        matchedAliases.push(entry);
        changed = true;
      }
    }
  }
  matchedAliases.sort((a, b) => a.alias.localeCompare(b.alias));

  const matchedCombos: ComboReference[] = [];
  for (const combo of combos) {
    const matchedModels: string[] = [];
    for (const rawEntry of combo.models) {
      const modelId = comboEntryModelId(rawEntry);
      if (modelId && affected.has(modelId.toLowerCase())) {
        matchedModels.push(modelId);
      }
    }
    if (matchedModels.length > 0) {
      matchedCombos.push({ id: combo.id, name: combo.name, matchedModels });
    }
  }
  return { aliases: matchedAliases, combos: matchedCombos };
}
