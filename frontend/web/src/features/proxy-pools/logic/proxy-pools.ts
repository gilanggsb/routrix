import { runApiAction, type ActionState } from '../../dashboard/logic/action-runner';
import {
  deleteProxyPool,
  saveProxyPool,
  type ProxyPoolPayload
} from '../services/proxy-pools-api';

export * from './proxy-pools-pure';

/** Create or update a proxy pool and refresh state on success. */
export function saveProxyPoolAction(
  ui: ActionState,
  editingId: string | null,
  payload: ProxyPoolPayload,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => saveProxyPool(editingId, payload), {
    successNotice: (data) =>
      editingId
        ? `Updated proxy pool "${data.proxyPool.id}".`
        : `Created proxy pool "${data.proxyPool.id}".`,
    onSuccess
  });
}

/** Delete a proxy pool and refresh state on success. */
export function deleteProxyPoolAction(
  ui: ActionState,
  id: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, () => deleteProxyPool(id), {
    successNotice: `Deleted proxy pool "${id}".`,
    onSuccess
  });
}
