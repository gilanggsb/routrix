<script lang="ts">
  import { onMount } from 'svelte';
  import type { ProxyPool } from '../../../lib/api-client';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    deleteProxyPoolAction,
    saveProxyPoolAction,
    testProxyPoolAction
  } from '../logic/proxy-pools';
  import { listProxyPools, type ProxyPoolPayload } from '../services/proxy-pools-api';
  import ProxyPoolForm from './ProxyPoolForm.svelte';
  import ProxyPoolTable from './ProxyPoolTable.svelte';
  import './ProxyPoolsPage.css';

  let pools: ProxyPool[] = $state([]);
  let editing: ProxyPool | null = $state(null);
  let loading = $state(true);
  let ui = $state(createActionState());

  async function loadPools() {
    loading = true;
    const res = await listProxyPools();
    loading = false;
    pools = res.proxyPools;
    if (res.error) ui.errorMsg = res.error;
  }

  onMount(() => {
    void loadPools();
  });

  async function handleSave(payload: ProxyPoolPayload) {
    await saveProxyPoolAction(ui, editing?.id ?? null, payload, async () => {
      editing = null;
      await loadPools();
    });
  }

  async function handleDelete(id: string) {
    await deleteProxyPoolAction(ui, id, async () => {
      if (editing?.id === id) editing = null;
      await loadPools();
    });
  }
</script>

<div class="proxy-pools-page">
  <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />
  <ProxyPoolForm
    {editing}
    busy={ui.busy}
    onsubmitPool={handleSave}
    oncancel={() => (editing = null)}
  />
  <ProxyPoolTable
    {pools}
    {loading}
    busy={ui.busy}
    ontest={(id) => void testProxyPoolAction(ui, id, loadPools)}
    onedit={(item) => (editing = item)}
    ondelete={(id) => void handleDelete(id)}
  />
</div>
