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
