<script lang="ts">
  import { onMount } from 'svelte';
  import {
    formatApiError,
    type ProviderConnection,
    type ProviderNode
  } from '../../../lib/api-client';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    deleteProviderConnection,
    deleteProviderNode,
    fetchProvidersAndNodes,
    saveProviderConnection,
    saveProviderNode,
    type ProviderConnectionPayload,
    type ProviderNodePayload
  } from '../services/providers-api';
  import SsrfTargetValidator from './SsrfTargetValidator.svelte';
  import ProviderConnectionForm from './ProviderConnectionForm.svelte';
  import ProviderConnectionTable from './ProviderConnectionTable.svelte';
  import ProviderNodeForm from './ProviderNodeForm.svelte';
  import ProviderNodeTable from './ProviderNodeTable.svelte';
  import './ProvidersPage.css';

  let connections: ProviderConnection[] = $state([]);
  let nodes: ProviderNode[] = $state([]);
  let editingConn: ProviderConnection | null = $state(null);
  let editingNode: ProviderNode | null = $state(null);
  let loading = $state(true);
  let busy = $state(false);
  let notice = $state('');
  let errorMsg = $state('');

  async function loadAll() {
    loading = true;
    const result = await fetchProvidersAndNodes();
    loading = false;
    connections = result.connections;
    nodes = result.nodes;
    if (result.error) errorMsg = result.error;
  }

  onMount(() => {
    void loadAll();
  });

  async function handleSaveConnection(payload: ProviderConnectionPayload) {
    busy = true;
    errorMsg = '';
    notice = '';
    const editingId = editingConn?.id ?? null;
    const res = await saveProviderConnection(editingId, payload);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = editingId
      ? `Updated provider connection "${res.data.connection.id}".`
      : `Created provider connection "${res.data.connection.id}".`;
    editingConn = null;
    await loadAll();
  }

  async function handleDeleteConnection(id: string) {
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await deleteProviderConnection(id);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = `Deleted provider connection "${id}".`;
    if (editingConn?.id === id) editingConn = null;
    await loadAll();
  }

  async function handleSaveNode(payload: ProviderNodePayload) {
    busy = true;
    errorMsg = '';
    notice = '';
    const editingId = editingNode?.id ?? null;
    const res = await saveProviderNode(editingId, payload);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = editingId
      ? `Updated provider node "${res.data.node.id}".`
      : `Created provider node "${res.data.node.id}".`;
    editingNode = null;
    await loadAll();
  }

  async function handleDeleteNode(id: string) {
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await deleteProviderNode(id);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = `Deleted provider node "${id}".`;
    if (editingNode?.id === id) editingNode = null;
    await loadAll();
  }
</script>

<div class="providers-page">
  <StatusBanner {errorMsg} {notice} />
  <SsrfTargetValidator {busy} />

  <div class="rx-grid cols-2">
    <ProviderConnectionForm
      editing={editingConn}
      {busy}
      onsubmitConnection={handleSaveConnection}
      oncancel={() => (editingConn = null)}
    />
    <ProviderNodeForm
      editing={editingNode}
      {busy}
      onsubmitNode={handleSaveNode}
      oncancel={() => (editingNode = null)}
    />
  </div>

  <ProviderConnectionTable
    {connections}
    {loading}
    onedit={(item) => (editingConn = item)}
    ondelete={(id) => void handleDeleteConnection(id)}
  />
  <ProviderNodeTable
    {nodes}
    {loading}
    onedit={(item) => (editingNode = item)}
    ondelete={(id) => void handleDeleteNode(id)}
  />
</div>
