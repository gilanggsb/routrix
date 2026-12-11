<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { Plus, Puzzle, Search, Server } from '@lucide/svelte';
  import type { ProviderConnection, ProviderNode } from '../../../lib/api-client';
  import { APP_ROUTES } from '../../../lib/routes';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    addProviderModelAction,
    buildProviderCatalog,
    deleteConnectionAction,
    deleteNodeAction,
    deleteProviderModelAction,
    deleteSelectedConnectionsAction,
    extractProviderModelRows,
    filterProviderCards,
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
    type ProviderCardItem,
    type ProviderStatusFilter
  } from '../logic/providers';
  import {
    fetchProviderModelCatalog,
    fetchProvidersAndNodes,
    type ProviderConnectionPayload,
    type ProviderNodePayload
  } from '../services/providers-api';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import ProviderCard from './ProviderCard.svelte';
  import ProviderConnectionForm from './ProviderConnectionForm.svelte';
  import ProviderDetailView from './ProviderDetailView.svelte';
  import ProviderNodeForm from './ProviderNodeForm.svelte';
  import SsrfTargetValidator from './SsrfTargetValidator.svelte';
  import './ProvidersPage.css';

  let connections: ProviderConnection[] = $state([]);
  let nodes: ProviderNode[] = $state([]);
  let modelAliases: Record<string, string> = $state({});
  let availableModels: string[] = $state([]);
  let loading = $state(true);
  let ui = $state(createActionState());

  let searchQuery = $state('');
  let statusFilter: ProviderStatusFilter = $state('all');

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

  let filteredCustomCards = $derived(
    filterProviderCards(catalog.customCards, searchQuery, statusFilter)
  );
  let filteredBuiltinCards = $derived(
    filterProviderCards(catalog.builtinCards, searchQuery, statusFilter)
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

  async function handleToggleConnection(conn: ProviderConnection, nextActive: boolean) {
    await toggleConnectionActiveAction(ui, conn, nextActive, loadAll);
  }

  async function handleToggleProvider(card: ProviderCardItem, nextActive: boolean) {
    await toggleProviderActiveAction(ui, card.connections, nextActive, loadAll);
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
        ontoggleConnection={(conn, next) => void handleToggleConnection(conn, next)}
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
    <SsrfTargetValidator busy={ui.busy} />

    <div class="providers-toolbar">
      <div class="search-input-wrap">
        <Search size={15} class="search-icon" />
        <input
          type="search"
          class="toolbar-search"
          bind:value={searchQuery}
          placeholder="Search providers..."
          aria-label="Search providers"
        />
      </div>

      <div class="toolbar-actions">
        <select
          class="toolbar-select"
          bind:value={statusFilter}
          aria-label="Filter providers by connection status"
        >
          <option value="all">All Status</option>
          <option value="connected">Connected</option>
          <option value="disabled">Disabled</option>
          <option value="empty">No connections</option>
        </select>

        <button
          type="button"
          class="rx-btn small"
          disabled={ui.busy}
          onclick={() => openAddConnectionModal(null)}
        >
          <Plus size={15} />
          <span>Add Connection</span>
        </button>
      </div>
    </div>

    {#if loading}
      <section class="rx-card">
        <p class="rx-muted">Loading providers and nodes…</p>
      </section>
    {:else}
      <section class="provider-section" aria-labelledby="custom-providers-heading">
        <div class="section-header">
          <h2 id="custom-providers-heading">Custom Providers (Compatible Nodes)</h2>
          <div class="section-actions">
            <button
              type="button"
              class="rx-btn small"
              disabled={ui.busy}
              onclick={() => openAddNodeModal('anthropic-compatible')}
            >
              <Plus size={15} />
              <span>Add Anthropic Compatible</span>
            </button>
            <button
              type="button"
              class="rx-btn secondary small"
              disabled={ui.busy}
              onclick={() => openAddNodeModal('openai-compatible')}
            >
              <Plus size={15} />
              <span>Add OpenAI Compatible</span>
            </button>
          </div>
        </div>

        {#if catalog.customCards.length === 0}
          <div class="empty-dashed-box">
            <Puzzle size={18} />
            <span>No custom provider nodes — use buttons above to add OpenAI/Anthropic compatible endpoints</span>
          </div>
        {:else if filteredCustomCards.length === 0}
          <div class="empty-dashed-box">
            <span class="rx-muted">No custom providers match your search or status filter.</span>
          </div>
        {:else}
          <div class="providers-grid">
            {#each filteredCustomCards as card (card.id)}
              <ProviderCard
                {card}
                busy={ui.busy}
                onopen={openProvider}
                ontoggleProvider={(c, next) => void handleToggleProvider(c, next)}
              />
            {/each}
          </div>
        {/if}
      </section>

      <section class="provider-section" aria-labelledby="core-providers-heading">
        <div class="section-header">
          <div class="card-header-title">
            <Server size={17} class="card-header-icon" />
            <h2 id="core-providers-heading">Core Providers</h2>
          </div>
        </div>

        {#if filteredBuiltinCards.length === 0}
          <div class="empty-dashed-box">
            <span class="rx-muted">No core providers match your search or status filter.</span>
          </div>
        {:else}
          <div class="providers-grid">
            {#each filteredBuiltinCards as card (card.id)}
              <ProviderCard
                {card}
                busy={ui.busy}
                onopen={openProvider}
                ontoggleProvider={(c, next) => void handleToggleProvider(c, next)}
              />
            {/each}
          </div>
        {/if}
      </section>
    {/if}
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
