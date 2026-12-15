import type { ProxyPool } from '../../../lib/api-client';
import { createActionState } from '../../dashboard/logic/action-runner';
import {
  deleteProxyPoolAction,
  saveProxyPoolAction,
  testProxyPoolAction
} from '../logic/proxy-pools';
import { listProxyPools, type ProxyPoolPayload } from '../services/proxy-pools-api';

/** Reactive state and CRUD actions for the Proxy Pools management view. */
export class ProxyPoolsState {
  pools = $state<ProxyPool[]>([]);
  editing = $state<ProxyPool | null>(null);
  loading = $state(true);
  ui = $state(createActionState());

  loadPools = async (): Promise<void> => {
    this.loading = true;
    const res = await listProxyPools();
    this.loading = false;
    this.pools = res.proxyPools;
    if (res.error) this.ui.errorMsg = res.error;
  };

  save = async (payload: ProxyPoolPayload): Promise<void> => {
    await saveProxyPoolAction(this.ui, this.editing?.id ?? null, payload, async () => {
      this.editing = null;
      await this.loadPools();
    });
  };

  remove = async (id: string): Promise<void> => {
    await deleteProxyPoolAction(this.ui, id, async () => {
      if (this.editing?.id === id) this.editing = null;
      await this.loadPools();
    });
  };

  test = (id: string): void => {
    void testProxyPoolAction(this.ui, id, this.loadPools);
  };

  startEdit = (item: ProxyPool): void => {
    this.editing = item;
  };

  cancelEdit = (): void => {
    this.editing = null;
  };
}
