import type { ComboItem } from '../../../lib/api-client';
import type { ComboPayload } from '../services/models-api';

export const DEFAULT_ALIAS_TARGET = 'openai/gpt-4o';
export const DEFAULT_COMBO_MODELS = 'openai/gpt-4o, claude/claude-sonnet-4-20250514';

export interface ComboDraft {
  id: string;
  name: string;
  kind: string;
  modelsText: string;
}

/** Format combo model entries as a comma-separated string for form editing. */
export function formatComboModels(models: unknown[]): string {
  return models.map((m) => (typeof m === 'string' ? m : JSON.stringify(m))).join(', ');
}

/** Parse comma-separated combo model input into trimmed non-empty model IDs. */
export function parseComboModels(text: string): string[] {
  return text
    .split(',')
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
}

/** Build form draft state from an existing combo or defaults. */
export function comboDraftFromModel(editing: ComboItem | null): ComboDraft {
  if (!editing) {
    return {
      id: '',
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
