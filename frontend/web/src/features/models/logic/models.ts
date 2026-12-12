import type { ComboItem } from '../../../lib/api-client';
import { runApiAction, runBatchMutation, type ActionState } from '../../dashboard/logic/action-runner';
import {
  deleteCombo,
  deleteModelAlias,
  saveCombo,
  saveModelAlias,
  type ComboPayload
} from '../services/models-api';
import { comboModelStrings } from './models-pure';

export * from './models-pure';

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
  const res = await runApiAction(ui, () => saveModelAlias(cleanAlias, cleanModel), {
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
  return runApiAction(ui, () => deleteModelAlias(alias), {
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
  return runApiAction(ui, () => saveCombo(editingId, payload), {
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
  return runApiAction(ui, () => deleteCombo(id), {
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
    successNotice: (count) => `Deleted ${count} combo${count === 1 ? '' : 's'}.`,
    onDone: onSuccess
  });
}
