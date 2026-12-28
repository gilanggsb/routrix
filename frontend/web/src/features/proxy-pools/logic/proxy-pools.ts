import { isPending, runApiAction, type ActionState } from '../../dashboard/logic/action-runner.ts';
import {
  proxyPoolDeleteKey,
  proxyPoolKey,
  proxyPoolTestKey,
  SAVE_POOL_KEY
} from './proxy-pools-pure.ts';
import {
  deleteProxyPool,
  saveProxyPool,
  testProxyPool,
  type ProxyPoolPayload
} from '../services/proxy-pools-api.ts';

export * from './proxy-pools-pure.ts';

/** True when one pool row must wait: its own Test or Delete runs. Other rows stay usable. */
export function isProxyPoolRowLocked(ui: ActionState, id: string): boolean {
  return isPending(ui, proxyPoolKey(id));
}

/** True while the pool form save runs. */
export function isProxyPoolSaving(ui: ActionState): boolean {
  return isPending(ui, SAVE_POOL_KEY);
}

/** Create or update a proxy pool and refresh state on success. */
export function saveProxyPoolAction(
  ui: ActionState,
  editingId: string | null,
  payload: ProxyPoolPayload,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, SAVE_POOL_KEY, () => saveProxyPool(editingId, payload), {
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
  return runApiAction(ui, proxyPoolDeleteKey(id), () => deleteProxyPool(id), {
    successNotice: `Deleted proxy pool "${id}".`,
    onSuccess
  });
}

/** Probe a proxy pool via SSRF-guarded test endpoint and refresh state on success. */
export function testProxyPoolAction(
  ui: ActionState,
  id: string,
  onSuccess: () => Promise<void>
) {
  return runApiAction(ui, proxyPoolTestKey(id), () => testProxyPool(id), {
    successNotice: (data) =>
      `Proxy pool "${id}" probe: ${data.valid ? 'reachable' : data.testStatus}.`,
    onSuccess
  });
}
