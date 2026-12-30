import type { ApiKeyMeta } from '../../../lib/api-client.ts';
import { isPending, runApiAction, type ActionState } from '../../dashboard/logic/action-runner.ts';
import {
  deleteApiKey,
  saveApiKey,
  updateApiKeyLimits,
  type ApiKeyUpdatePayload,
  type CreateApiKeyPayload
} from '../services/keys-api.ts';
import { generatePlaintextApiKey, generateUniqueKeyId } from './keys-pure.ts';

export * from './keys-pure.ts';
export * from './limits-pure.ts';
export * from './privacy-override.ts';

/** Pending key for the Create Key form. */
export const CREATE_KEY_KEY = 'create:key';

/** Pending key for one API key. Any `key:<id>:…` key locks the whole row. */
export function keyActionKey(id: string, action?: string): string {
  return action ? `key:${id}:${action}` : `key:${id}`;
}

/** True while any action on this key runs (restrict, allow list, limits, enable, delete, privacy). */
export function isKeyLocked(ui: ActionState, id: string): boolean {
  return isPending(ui, keyActionKey(id));
}

/** Create or update an API key and refresh state on success. */
export function saveKeyAction(
  ui: ActionState,
  editingId: string | null,
  payload: CreateApiKeyPayload,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, editingId ? keyActionKey(editingId, 'save') : CREATE_KEY_KEY, () => saveApiKey(editingId, payload), {
    successNotice: (data) =>
      editingId
        ? `Updated API key metadata for "${data.apiKey.name}".`
        : `Created API key "${data.apiKey.name}".`,
    onSuccess
  });
}

/** Generate a new unique API key and return its one-time plaintext secret via callback. */
export async function createGeneratedKeyAction(
  ui: ActionState,
  rawName: string,
  onCreated: (plaintextKey: string, created: ApiKeyMeta) => Promise<void>
): Promise<boolean> {
  const name = rawName.trim();
  if (!name) {
    ui.errorMsg = 'Key name is required.';
    ui.notice = '';
    return false;
  }

  const id = generateUniqueKeyId();
  const plaintextKey = generatePlaintextApiKey();
  const res = await runApiAction(
    ui,
    CREATE_KEY_KEY,
    () =>
      saveApiKey(null, {
        id,
        name,
        plaintextKey,
        isActive: true,
        accessRestricted: false,
        accessAllow: null
      }),
    {
      successNotice: `Created API key "${name}".`,
      onSuccess: async (data) => {
        await onCreated(plaintextKey, data.apiKey);
      }
    }
  );
  return res.ok;
}

/** Update an existing API key's active status or access restriction metadata. */
export function updateKeyMetadataAction(
  ui: ActionState,
  key: ApiKeyMeta,
  patch: Partial<Pick<ApiKeyMeta, 'name' | 'isActive' | 'accessRestricted' | 'accessAllow'>>,
  onSuccess: () => Promise<void>,
  action = 'update'
) {
  const payload: CreateApiKeyPayload = {
    id: key.id,
    name: patch.name ?? key.name,
    plaintextKey: '',
    isActive: patch.isActive ?? key.isActive,
    accessRestricted: patch.accessRestricted ?? key.accessRestricted,
    accessAllow: patch.accessAllow !== undefined ? patch.accessAllow : key.accessAllow
  };
  return runApiAction(ui, keyActionKey(key.id, action), () => saveApiKey(key.id, payload), {
    successNotice: `Updated "${payload.name}".`,
    onSuccess
  });
}

/** Partially update only limit policy fields for an existing API key. */
export async function updateKeyLimitsAction(
  ui: ActionState,
  key: ApiKeyMeta,
  payload: ApiKeyUpdatePayload,
  onSuccess: () => Promise<void>
): Promise<string | null> {
  const res = await runApiAction(ui, keyActionKey(key.id, 'limits'), () => updateApiKeyLimits(key.id, payload), {
    successNotice: `Updated limits for "${key.name}".`,
    onSuccess
  });
  return res.ok ? null : res.errorMsg;
}

/** Delete an API key and refresh state on success. */
export function deleteKeyAction(
  ui: ActionState,
  id: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, keyActionKey(id, 'delete'), () => deleteApiKey(id), {
    successNotice: 'Deleted API key.',
    onSuccess
  });
}
