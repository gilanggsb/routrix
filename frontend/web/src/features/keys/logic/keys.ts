import { runApiAction, type ActionState } from '../../dashboard/logic/action-runner';
import { deleteApiKey, saveApiKey, type CreateApiKeyPayload } from '../services/keys-api';

export * from './keys-pure';

/** Create or update an API key and refresh state on success. */
export function saveKeyAction(
  ui: ActionState,
  editingId: string | null,
  payload: CreateApiKeyPayload,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => saveApiKey(editingId, payload), {
    successNotice: (data) =>
      editingId
        ? `Updated API key metadata for "${data.apiKey.id}".`
        : `Stored encrypted API key "${data.apiKey.id}". Plaintext key is not retained or displayed.`,
    onSuccess
  });
}

/** Delete an API key and refresh state on success. */
export function deleteKeyAction(
  ui: ActionState,
  id: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => deleteApiKey(id), {
    successNotice: `Deleted API key "${id}".`,
    onSuccess
  });
}
