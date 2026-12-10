<script lang="ts">
  import { onMount } from 'svelte';
  import { formatApiError, type ProxyPool } from '../../../lib/api-client';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    deleteProxyPool,
    listProxyPools,
    saveProxyPool,
    type ProxyPoolPayload
  } from '../services/proxy-pools-api';
  import ProxyPoolForm from './ProxyPoolForm.svelte';
  import ProxyPoolTable from './ProxyPoolTable.svelte';
  import './ProxyPoolsPage.css';

  let pools: ProxyPool[] = $state([]);
  let editing: ProxyPool | null = $state(null);
  let loading = $state(true);
  let busy = $state(false);
  let errorMsg = $state('');
  let notice = $state('');

  async function loadPools() {
    loading = true;
    const res = await listProxyPools();
    loading = false;
    pools = res.proxyPools;
    if (res.error) errorMsg = res.error;
  }

  onMount(() => {
    void loadPools();
  });

  async function handleSave(payload: ProxyPoolPayload) {
    busy = true;
    errorMsg = '';
    notice = '';
    const editingId = editing?.id ?? null;
    const res = await saveProxyPool(editingId, payload);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = editingId
      ? `Updated proxy pool "${res.data.proxyPool.id}".`
      : `Created proxy pool "${res.data.proxyPool.id}".`;
    editing = null;
    await loadPools();
  }

  async function handleDelete(id: string) {
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await deleteProxyPool(id);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = `Deleted proxy pool "${id}".`;
    if (editing?.id === id) editing = null;
    await loadPools();
  }
</script>

<div class="proxy-pools-page">
  <StatusBanner {errorMsg} {notice} />
  <ProxyPoolForm
    {editing}
    {busy}
    onsubmitPool={handleSave}
    oncancel={() => (editing = null)}
  />
  <ProxyPoolTable
    {pools}
    {loading}
    onedit={(item) => (editing = item)}
    ondelete={(id) => void handleDelete(id)}
  />
</div>
