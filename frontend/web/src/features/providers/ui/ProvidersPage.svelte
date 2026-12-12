<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import type { ProviderConnection, ProviderNode } from '../../../lib/api-client';
  import { APP_ROUTES } from '../../../lib/routes';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    addProviderModelAction,
    buildProviderCatalog,
    deleteConnectionAction,
    deleteNodeAction,
    deleteProviderModelAction,
    deleteSelectedConnectionsAction,
    extractProviderModelRows,
    importProviderModelsAction,
    reorderConnectionsAction,
    resolveProviderModelPrefix,
    saveConnectionAction,
    saveNodeAction,
    testAllConnectionsAction,
    testConnectionAction,
    testNodeAction,
    testProviderModelAction,
    toggleConnectionActiveAction,
    toggleProviderActiveAction,
    type ProviderCardItem
  } from '../logic/providers';
  import {
    fetchProviderModelCatalog,
    fetchProvidersAndNodes,
    type ProviderConnectionPayload,
    type ProviderNodePayload
  } from '../services/providers-api';
  import ProviderConnectionForm from './ProviderConnectionForm.svelte';
  import ProviderDetailView from './ProviderDetailView.svelte';
  import ProviderNodeForm from './ProviderNodeForm.svelte';
  import ProvidersCatalogView from './ProvidersCatalogView.svelte';
  import './ProvidersPage.css';

  let connections: ProviderConnection[] = $state([]);
  let nodes: ProviderNode[] = $state([]);
  let modelAliases: Record<string, string> = $state({});
  let availableModels: string[] = $state([]);
  let loading = $state(true);
  let ui = $state(createActionState());

  let showConnectionModal = $state(false);
  let editingConn: ProviderConnection | null = $state(null);
  let connectionDefaultProvider: string | undefined = $state(undefined);
  let connectionDefaultBaseUrl: string | undefined = $state(undefined);

  let showNodeModal = $state(false);
  let editingNode: ProviderNode | null = $state(null);
  let defaultNodeType: 'openai-compatible' | 'anthropic-compatible' = $state('openai-compatible');

  let selectedProviderId = $derived(page.url.searchParams.get('provider'));

  let catalog = $derived(buildProviderCatalog(connections, nodes));
  let allCards = $derived([...catalog.customCards, ...catalog.builtinCards]);
  let providerFormOptions = $derived(
    allCards.map((card) => ({
      id: card.id,
      label: card.kind === 'custom' ? `${card.name} (${card.subtitle})` : card.name
    }))
  );
  let selectedCard = $derived(
    selectedProviderId ? (allCards.find((card) => card.id === selectedProviderId) ?? null) : null
  );
  let selectedPrefix = $derived(selectedCard ? resolveProviderModelPrefix(selectedCard) : '');
  let selectedModelRows = $derived(
    selectedCard ? extractProviderModelRows(selectedCard, modelAliases, availableModels) : []
  );

  async function loadAll() {
    loading = true;
    const [result, modelsResult] = await Promise.all([
      fetchProvidersAndNodes(),
      fetchProviderModelCatalog()
    ]);
    loading = false;
    connections = result.connections;
    nodes = result.nodes;
    modelAliases = modelsResult.aliases;
    availableModels = modelsResult.models;
    if (result.error) ui.errorMsg = result.error;
    else if (modelsResult.error) ui.errorMsg = modelsResult.error;
  }

  async function refreshModels() {
    const modelsResult = await fetchProviderModelCatalog();
    modelAliases = modelsResult.aliases;
    availableModels = modelsResult.models;
    if (modelsResult.error) ui.errorMsg = modelsResult.error;
  }

  onMount(() => {
    void loadAll();
  });

  function openProvider(id: string) {
    void goto(`${APP_ROUTES.providers}?provider=${encodeURIComponent(id)}`);
  }

  function backToGrid() {
    void goto(APP_ROUTES.providers);
  }

  function openAddConnectionModal(card?: ProviderCardItem | null) {
    editingConn = null;
    connectionDefaultProvider = card?.id;
    connectionDefaultBaseUrl = card?.defaultBaseUrl;
    showConnectionModal = true;
  }

  function openEditConnectionModal(conn: ProviderConnection) {
    editingConn = conn;
    connectionDefaultProvider = conn.provider;
    connectionDefaultBaseUrl = undefined;
    showConnectionModal = true;
  }

  function openAddNodeModal(nodeType: 'openai-compatible' | 'anthropic-compatible') {
    editingNode = null;
    defaultNodeType = nodeType;
    showNodeModal = true;
  }

  function openEditNodeModal(node: ProviderNode) {
    editingNode = node;
    defaultNodeType =
      node.type === 'anthropic-compatible' ? 'anthropic-compatible' : 'openai-compatible';
    showNodeModal = true;
  }

  async function handleSaveConnection(payload: ProviderConnectionPayload) {
    await saveConnectionAction(ui, editingConn?.id ?? null, payload, async () => {
      showConnectionModal = false;
      editingConn = null;
      await loadAll();
    });
  }

  async function handleDeleteConnection(id: string, name?: string) {
    await deleteConnectionAction(
      ui,
      id,
      async () => {
        if (editingConn?.id === id) {
          editingConn = null;
          showConnectionModal = false;
        }
        await loadAll();
      },
      name
    );
  }

  async function handleSaveNode(payload: ProviderNodePayload) {
    await saveNodeAction(ui, editingNode?.id ?? null, payload, async () => {
      showNodeModal = false;
      editingNode = null;
      await loadAll();
    });
  }

  async function handleDeleteNode(id: string, name?: string) {
    await deleteNodeAction(
      ui,
      id,
      async () => {
        if (editingNode?.id === id) {
          editingNode = null;
          showNodeModal = false;
        }
        await loadAll();
        if (selectedProviderId === id) backToGrid();
      },
      name
    );
  }
</script>

<div class="providers-page">
  <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />

  {#if selectedProviderId}
    {#if loading && !selectedCard}
      <section class="rx-card">
        <p class="rx-muted">Loading provider details…</p>
      </section>
    {:else if selectedCard}
      <ProviderDetailView
        card={selectedCard}
        prefix={selectedPrefix}
        modelRows={selectedModelRows}
        busy={ui.busy}
        onback={backToGrid}
        onaddConnection={() => openAddConnectionModal(selectedCard)}
        oneditConnection={openEditConnectionModal}
        ondeleteConnection={(id) =>
          void handleDeleteConnection(
            id,
            selectedCard.connections.find((conn) => conn.id === id)?.name
          )}
        ondeleteSelectedConnections={(ids) =>
          void deleteSelectedConnectionsAction(ui, ids, loadAll)}
        onreorderConnection={(id, dir) =>
          void reorderConnectionsAction(ui, selectedCard.connections, id, dir, loadAll)}
        ontestConnection={(id) =>
          void testConnectionAction(
            ui,
            id,
            selectedCard.connections.find((conn) => conn.id === id)?.name
          )}
        ontestAllConnections={() => void testAllConnectionsAction(ui, selectedCard.connections)}
        ontoggleConnection={(conn, next) =>
          void toggleConnectionActiveAction(ui, conn, next, loadAll)}
        oneditNode={openEditNodeModal}
        ontestNode={(id) => void testNodeAction(ui, id, selectedCard.node?.name)}
        ondeleteNode={(id) => void handleDeleteNode(id, selectedCard.node?.name)}
        onaddModel={(modelInput) =>
          addProviderModelAction(ui, selectedPrefix, modelInput, selectedModelRows, refreshModels)}
        ondeleteModel={(aliasKey) =>
          void deleteProviderModelAction(ui, aliasKey, refreshModels)}
        onimportModels={(connId) =>
          void importProviderModelsAction(
            ui,
            connId,
            selectedPrefix,
            selectedModelRows,
            refreshModels
          )}
        ontestModel={(fullModel) => testProviderModelAction(ui, fullModel)}
      />
    {:else}
      <section class="rx-card empty-connections">
        <p class="empty-title">Provider "{selectedProviderId}" not found</p>
        <p class="rx-muted">It may have been deleted or not configured yet.</p>
        <button type="button" class="rx-btn small" onclick={backToGrid}>Back to Providers</button>
      </section>
    {/if}
  {:else}
    <ProvidersCatalogView
      {catalog}
      {loading}
      busy={ui.busy}
      onopenProvider={openProvider}
      onaddConnection={() => openAddConnectionModal(null)}
      onaddNode={openAddNodeModal}
      ontoggleProvider={(c, next) =>
        void toggleProviderActiveAction(ui, c.connections, next, loadAll)}
    />
  {/if}

  <ModalDialog
    open={showConnectionModal}
    title={editingConn ? `Edit Connection (${editingConn.name})` : 'Add Provider Connection'}
    onclose={() => {
      showConnectionModal = false;
      editingConn = null;
    }}
  >
    <ProviderConnectionForm
      editing={editingConn}
      defaultProvider={connectionDefaultProvider}
      defaultBaseUrl={connectionDefaultBaseUrl}
      providerOptions={providerFormOptions}
      busy={ui.busy}
      onsubmitConnection={handleSaveConnection}
      oncancel={() => {
        showConnectionModal = false;
        editingConn = null;
      }}
    />
  </ModalDialog>

  <ModalDialog
    open={showNodeModal}
    title={editingNode ? `Edit Node (${editingNode.name})` : 'Add Provider Node'}
    onclose={() => {
      showNodeModal = false;
      editingNode = null;
    }}
  >
    <ProviderNodeForm
      editing={editingNode}
      defaultType={defaultNodeType}
      busy={ui.busy}
      onsubmitNode={handleSaveNode}
      oncancel={() => {
        showNodeModal = false;
        editingNode = null;
      }}
    />
  </ModalDialog>
</div>
