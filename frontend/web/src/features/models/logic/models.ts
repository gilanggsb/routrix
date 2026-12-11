import type { ComboItem } from '../../../lib/api-client';
import { runApiAction, type ActionState } from '../../dashboard/logic/action-runner';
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
export async function deleteSelectedAliasesAction(
  ui: ActionState,
  aliases: ReadonlyArray<string>,
  onSuccess: () => Promise<void>
) {
  if (aliases.length === 0) return;
  ui.busy = true;
  ui.errorMsg = '';
  ui.notice = '';
  try {
    const results = await Promise.all(aliases.map((alias) => deleteModelAlias(alias)));
    const failed = results.find((res) => !res.ok);
    if (failed && !failed.ok) {
      ui.errorMsg = failed.error;
      await onSuccess();
      return;
    }
    ui.notice = `Deleted ${aliases.length} alias${aliases.length === 1 ? '' : 'es'}.`;
    await onSuccess();
  } finally {
    ui.busy = false;
  }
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
export async function deleteSelectedCombosAction(
  ui: ActionState,
  ids: ReadonlyArray<string>,
  onSuccess: () => Promise<void>
) {
  if (ids.length === 0) return;
  ui.busy = true;
  ui.errorMsg = '';
  ui.notice = '';
  try {
    const results = await Promise.all(ids.map((id) => deleteCombo(id)));
    const failed = results.find((res) => !res.ok);
    if (failed && !failed.ok) {
      ui.errorMsg = failed.error;
      await onSuccess();
      return;
    }
    ui.notice = `Deleted ${ids.length} combo${ids.length === 1 ? '' : 's'}.`;
    await onSuccess();
  } finally {
    ui.busy = false;
  }
}
