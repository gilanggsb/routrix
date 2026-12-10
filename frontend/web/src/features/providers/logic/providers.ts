import { runApiAction, type ActionState } from '../../dashboard/logic/action-runner';
import {
  deleteProviderConnection,
  deleteProviderNode,
  saveProviderConnection,
  saveProviderNode,
  validateOutboundTarget,
  type ProviderConnectionPayload,
  type ProviderNodePayload
} from '../services/providers-api';

export * from './providers-pure';

/** Validate an outbound provider URL via SSRF protection endpoint. */
export function validateTargetAction(ui: ActionState, rawUrl: string) {
  return runApiAction(ui, () => validateOutboundTarget(rawUrl.trim()), {
    successNotice: (data) => JSON.stringify(data)
  });
}

/** Save a new or edited provider connection and refresh state on success. */
export function saveConnectionAction(
  ui: ActionState,
  editingId: string | null,
  payload: ProviderConnectionPayload,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => saveProviderConnection(editingId, payload), {
    successNotice: (data) =>
      editingId
        ? `Updated provider connection "${data.connection.id}".`
        : `Created provider connection "${data.connection.id}".`,
    onSuccess
  });
}

/** Delete a provider connection and refresh state on success. */
export function deleteConnectionAction(
  ui: ActionState,
  id: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => deleteProviderConnection(id), {
    successNotice: `Deleted provider connection "${id}".`,
    onSuccess
  });
}

/** Save a new or edited provider node and refresh state on success. */
export function saveNodeAction(
  ui: ActionState,
  editingId: string | null,
  payload: ProviderNodePayload,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => saveProviderNode(editingId, payload), {
    successNotice: (data) =>
      editingId
        ? `Updated provider node "${data.node.id}".`
        : `Created provider node "${data.node.id}".`,
    onSuccess
  });
}

/** Delete a provider node and refresh state on success. */
export function deleteNodeAction(
  ui: ActionState,
  id: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => deleteProviderNode(id), {
    successNotice: `Deleted provider node "${id}".`,
    onSuccess
  });
}
