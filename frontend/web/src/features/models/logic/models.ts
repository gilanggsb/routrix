import { runApiAction, type ActionState } from '../../dashboard/logic/action-runner';
import {
  deleteCombo,
  deleteModelAlias,
  saveCombo,
  saveModelAlias,
  type ComboPayload
} from '../services/models-api';

export * from './models-pure';

/** Create or update a model alias and refresh state on success. */
export function saveAliasAction(
  ui: ActionState,
  alias: string,
  model: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => saveModelAlias(alias.trim(), model.trim()), {
    successNotice: (data) => `Mapped alias "${data.alias}" -> "${data.model}".`,
    onSuccess
  });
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

/** Delete a combo and refresh state on success. */
export function deleteComboAction(
  ui: ActionState,
  id: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => deleteCombo(id), {
    successNotice: `Deleted combo "${id}".`,
    onSuccess
  });
}
