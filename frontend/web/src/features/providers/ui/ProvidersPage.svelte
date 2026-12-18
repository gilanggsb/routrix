<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { APP_ROUTES } from '../../../lib/routes';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { resolveProviderModelPrefix } from '../logic/providers';
  import { ProvidersState } from '../state/providers-state.svelte';
  import ProviderConnectionForm from './ProviderConnectionForm.svelte';
  import ProviderDetailView from './ProviderDetailView.svelte';
  import ProviderNodeForm from './ProviderNodeForm.svelte';
  import ProvidersCatalogView from './ProvidersCatalogView.svelte';
  import './ProvidersPage.css';

  const state = new ProvidersState();

  let selectedProviderId = $derived(page.url.searchParams.get('provider'));
  let selectedCard = $derived(state.findCard(selectedProviderId));
  let selectedPrefix = $derived(selectedCard ? resolveProviderModelPrefix(selectedCard) : '');
  let selectedModelRows = $derived(selectedCard ? state.modelRowsFor(selectedCard) : []);

  onMount(() => {
    void state.loadAll();
  });

  function openProvider(id: string) {
    void goto(`${APP_ROUTES.providers}?provider=${encodeURIComponent(id)}`);
  }

  function backToGrid() {
    void goto(APP_ROUTES.providers);
  }
</script>

<div class="providers-page">
  <StatusBanner errorMsg={state.ui.errorMsg} notice={state.ui.notice} />

  {#if selectedProviderId}
    {#if state.loading && !selectedCard}
      <section class="rx-card">
        <p class="rx-muted">Loading provider details…</p>
      </section>
    {:else if selectedCard}
      <ProviderDetailView
        card={selectedCard}
        prefix={selectedPrefix}
        modelRows={selectedModelRows}
        busy={state.ui.busy}
        onback={backToGrid}
        onaddConnection={() => state.openAddConnectionModal(selectedCard)}
        oneditConnection={state.openEditConnectionModal}
        ondeleteConnection={(id) =>
          void state.deleteConnection(
            id,
            selectedCard.connections.find((conn) => conn.id === id)?.name
          )}
        ondeleteSelectedConnections={(ids) => void state.deleteSelectedConnections(ids)}
        onreorderConnection={(id, dir) =>
          void state.reorderConnection(selectedCard.connections, id, dir)}
        ontestConnection={(id) =>
          void state.testConnection(
            id,
            selectedCard.connections.find((conn) => conn.id === id)?.name
          )}
        ontestAllConnections={() => void state.testAllConnections(selectedCard.connections)}
        ontoggleConnection={(conn, next) => void state.toggleConnectionActive(conn, next)}
        oneditNode={state.openEditNodeModal}
        ontestNode={(id) => void state.testNode(id, selectedCard.node?.name)}
        ondeleteNode={(id) =>
          void state.deleteNode(id, selectedCard.node?.name, () => {
            if (selectedProviderId === id) backToGrid();
          })}
        onaddModel={(modelInput) => state.addModel(selectedPrefix, modelInput, selectedModelRows)}
        ondeleteModel={(aliasKey) => void state.deleteModel(aliasKey)}
        onimportModels={(connId) =>
          void state.importModels(connId, selectedPrefix, selectedModelRows)}
        ontestModel={state.testModel}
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
      catalog={state.catalog}
      loading={state.loading}
      busy={state.ui.busy}
      showAllApiKey={state.showAllApiKey}
      onopenProvider={openProvider}
      onaddConnection={() => state.openAddConnectionModal(null)}
      onaddNode={state.openAddNodeModal}
      ontoggleProvider={(c, next) => void state.toggleProviderActive(c, next)}
      ontoggleShowAllApiKey={state.toggleShowAllApiKey}
    />
  {/if}

  <ModalDialog
    open={state.showConnectionModal}
    title={state.editingConn
      ? `Edit Connection (${state.editingConn.name})`
      : 'Add Provider Connection'}
    onclose={state.closeConnectionModal}
  >
    <ProviderConnectionForm
      editing={state.editingConn}
      defaultProvider={state.connectionDefaultProvider}
      defaultBaseUrl={state.connectionDefaultBaseUrl}
      providerOptions={state.providerFormOptions}
      busy={state.ui.busy}
      onsubmitConnection={state.saveConnection}
      oncancel={state.closeConnectionModal}
    />
  </ModalDialog>

  <ModalDialog
    open={state.showNodeModal}
    title={state.editingNode ? `Edit Node (${state.editingNode.name})` : 'Add Provider Node'}
    onclose={state.closeNodeModal}
  >
    <ProviderNodeForm
      editing={state.editingNode}
      defaultType={state.defaultNodeType}
      busy={state.ui.busy}
      onsubmitNode={state.saveNode}
      oncancel={state.closeNodeModal}
    />
  </ModalDialog>
</div>
