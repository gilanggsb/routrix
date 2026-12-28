import type { ComboItem } from '../../../lib/api-client.ts';
import {
  isPending,
  runApiAction,
  runBatchMutation,
  type ActionState
} from '../../dashboard/logic/action-runner.ts';
import {
  deleteCombo,
  deleteModelAlias,
  saveCombo,
  saveModelAlias,
  type ComboPayload
} from '../services/models-api.ts';
import { comboModelStrings } from './models-pure.ts';

export * from './models-pure.ts';

/** Pending key for the Create Alias form (an alias that is not saved yet). */
export const CREATE_ALIAS_KEY = 'create:alias';
/** Pending key for the Create Combo form (a combo that is not saved yet). */
export const CREATE_COMBO_KEY = 'create:combo';
/** Pending key for a bulk alias delete. Locks alias rows only. */
export const BULK_ALIASES_KEY = 'bulk:aliases';
/** Pending key for a bulk combo delete. Locks combo rows only. */
export const BULK_COMBOS_KEY = 'bulk:combos';

/** Pending key for one alias row. */
export function aliasKey(alias: string): string {
  return `alias:${alias}`;
}

/** Pending key for one combo row. */
export function comboKey(id: string): string {
  return `combo:${id}`;
}

/** Pending key for deleting one alias. A sub-key of the row key, so it locks the row and shows a spinner on Delete only. */
export function aliasDeleteKey(alias: string): string {
  return `${aliasKey(alias)}:delete`;
}

/** Pending key for deleting one combo. A sub-key of the row key, so it locks the row and shows a spinner on Delete only. */
export function comboDeleteKey(id: string): string {
  return `${comboKey(id)}:delete`;
}

/** Key for the alias form save: the alias row when editing, else the create key. */
export function aliasSaveKey(editingAlias: string | null): string {
  return editingAlias ? aliasKey(editingAlias) : CREATE_ALIAS_KEY;
}

/** Key for the combo form save: the combo row when editing, else the create key. */
export function comboSaveKey(editingId: string | null): string {
  return editingId ? comboKey(editingId) : CREATE_COMBO_KEY;
}

/** True when one alias row must wait: its own action or a bulk alias delete runs. Combos never count. */
export function isAliasRowLocked(ui: ActionState, alias: string): boolean {
  return isPending(ui, aliasKey(alias)) || isPending(ui, BULK_ALIASES_KEY);
}

/** True when the alias list-wide controls must wait: any alias row action or a bulk delete runs. */
export function isAliasListLocked(ui: ActionState): boolean {
  return isPending(ui, 'alias') || isPending(ui, BULK_ALIASES_KEY);
}

/** True when one combo row must wait: its own action or a bulk combo delete runs. Aliases never count. */
export function isComboRowLocked(ui: ActionState, id: string): boolean {
  return isPending(ui, comboKey(id)) || isPending(ui, BULK_COMBOS_KEY);
}

/** True when the combo list-wide controls must wait: any combo row action or a bulk delete runs. */
export function isComboListLocked(ui: ActionState): boolean {
  return isPending(ui, 'combo') || isPending(ui, BULK_COMBOS_KEY);
}

/** Create or update a model alias (cleaning up old key when renamed) and refresh state on success. */
export async function saveAliasAction(
  ui: ActionState,
  editingAlias: string | null,
  alias: string,
  model: string,
  onSuccess: () => Promise<void>
) {
  const cleanAlias = alias.trim();
  const cleanModel = model.trim();
  const res = await runApiAction(ui, aliasSaveKey(editingAlias), () => saveModelAlias(cleanAlias, cleanModel), {
    successNotice: (data) => `Mapped alias "${data.alias}" -> "${data.model}".`,
    onSuccess: async () => {
      if (editingAlias && editingAlias !== cleanAlias) {
        await deleteModelAlias(editingAlias);
      }
      await onSuccess();
    }
  });
  return res;
}

/** Delete a model alias and refresh state on success. */
export function deleteAliasAction(
  ui: ActionState,
  alias: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, aliasDeleteKey(alias), () => deleteModelAlias(alias), {
    successNotice: `Deleted alias "${alias}".`,
    onSuccess
  });
}

/** Delete multiple selected model aliases and refresh state on success. */
export function deleteSelectedAliasesAction(
  ui: ActionState,
  aliases: ReadonlyArray<string>,
  onSuccess: () => Promise<void>
) {
  return runBatchMutation(ui, aliases, deleteModelAlias, {
    key: BULK_ALIASES_KEY,
    successNotice: (count) => `Deleted ${count} alias${count === 1 ? '' : 'es'}.`,
    onDone: onSuccess
  });
}

/** Create or update a combo and refresh state on success. */
export function saveComboAction(
  ui: ActionState,
  editingId: string | null,
  payload: ComboPayload,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, comboSaveKey(editingId), () => saveCombo(editingId, payload), {
    successNotice: (data) =>
      editingId
        ? `Updated combo "${data.combo.name}".`
        : `Created combo "${data.combo.name}".`,
    onSuccess
  });
}

/** Update only a combo's routing strategy (`fallback` | `round-robin`) inline. */
export function updateComboStrategyAction(
  ui: ActionState,
  combo: ComboItem,
  nextKind: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(
    ui,
    comboKey(combo.id),
    () =>
      saveCombo(combo.id, {
        id: combo.id,
        name: combo.name,
        kind: nextKind,
        models: comboModelStrings(combo)
      }),
    {
      successNotice: `Updated "${combo.name}" strategy to ${nextKind}.`,
      onSuccess
    }
  );
}

/** Delete a combo and refresh state on success. */
export function deleteComboAction(
  ui: ActionState,
  id: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, comboDeleteKey(id), () => deleteCombo(id), {
    successNotice: 'Deleted combo.',
    onSuccess
  });
}

/** Delete multiple selected combos and refresh state on success. */
export function deleteSelectedCombosAction(
  ui: ActionState,
  ids: ReadonlyArray<string>,
  onSuccess: () => Promise<void>
) {
  return runBatchMutation(ui, ids, deleteCombo, {
    key: BULK_COMBOS_KEY,
    successNotice: (count) => `Deleted ${count} combo${count === 1 ? '' : 's'}.`,
    onDone: onSuccess
  });
}
