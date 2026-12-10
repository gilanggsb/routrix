<script lang="ts">
  import { onMount } from 'svelte';
  import type { ProviderConnection, ProviderNode } from '../../../lib/api-client';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    deleteConnectionAction,
    deleteNodeAction,
    saveConnectionAction,
    saveNodeAction,
    testConnectionAction,
    testNodeAction
  } from '../logic/providers';
  import {
    fetchProvidersAndNodes,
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
  let ui = $state(createActionState());

  async function loadAll() {
    loading = true;
    const result = await fetchProvidersAndNodes();
    loading = false;
    connections = result.connections;
    nodes = result.nodes;
    if (result.error) ui.errorMsg = result.error;
  }

  onMount(() => {
    void loadAll();
  });

  async function handleSaveConnection(payload: ProviderConnectionPayload) {
    await saveConnectionAction(ui, editingConn?.id ?? null, payload, async () => {
      editingConn = null;
      await loadAll();
    });
  }

  async function handleDeleteConnection(id: string) {
    await deleteConnectionAction(ui, id, async () => {
      if (editingConn?.id === id) editingConn = null;
      await loadAll();
    });
  }

  async function handleSaveNode(payload: ProviderNodePayload) {
    await saveNodeAction(ui, editingNode?.id ?? null, payload, async () => {
      editingNode = null;
      await loadAll();
    });
  }

  async function handleDeleteNode(id: string) {
    await deleteNodeAction(ui, id, async () => {
      if (editingNode?.id === id) editingNode = null;
      await loadAll();
    });
  }
</script>

<div class="providers-page">
  <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />
  <SsrfTargetValidator busy={ui.busy} />

  <div class="rx-grid cols-2">
    <ProviderConnectionForm
      editing={editingConn}
      busy={ui.busy}
      onsubmitConnection={handleSaveConnection}
      oncancel={() => (editingConn = null)}
    />
    <ProviderNodeForm
      editing={editingNode}
      busy={ui.busy}
      onsubmitNode={handleSaveNode}
      oncancel={() => (editingNode = null)}
    />
  </div>

  <ProviderConnectionTable
    {connections}
    {loading}
    busy={ui.busy}
    ontest={(id) => void testConnectionAction(ui, id)}
    onedit={(item) => (editingConn = item)}
    ondelete={(id) => void handleDeleteConnection(id)}
  />
  <ProviderNodeTable
    {nodes}
    {loading}
    busy={ui.busy}
    ontest={(id) => void testNodeAction(ui, id)}
    onedit={(item) => (editingNode = item)}
    ondelete={(id) => void handleDeleteNode(id)}
  />
</div>
