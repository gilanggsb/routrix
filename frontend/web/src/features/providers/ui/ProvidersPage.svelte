<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { APP_ROUTES } from '../../../lib/routes';
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import ErrorToast from '../../dashboard/ui/ErrorToast.svelte';
  import SuccessToast from '../../dashboard/ui/SuccessToast.svelte';
  import { resolveProviderModelPrefix } from '../logic/providers';
  import { ProvidersState } from '../state/providers-state.svelte';
  import EnvironmentView from './EnvironmentView.svelte';
  import EnvVarForm from './EnvVarForm.svelte';
  import ProviderPicker from './ProviderPicker.svelte';
  import ProviderConnectionForm from './ProviderConnectionForm.svelte';
  import ProviderDetailView from './ProviderDetailView.svelte';
  import ProviderNodeForm from './ProviderNodeForm.svelte';
  import ProvidersCatalogView from './ProvidersCatalogView.svelte';
  import ReauthPasswordField from './ReauthPasswordField.svelte';
  import './ProvidersPage.css';

  const TABS = [
    { id: 'providers', label: 'Providers' },
    { id: 'nodes', label: 'Nodes' },
    { id: 'environment', label: 'Environment' }
  ];

  const providersState = new ProvidersState();

  let activeTab = $derived(
    TABS.find((tab) => tab.id === page.url.searchParams.get('tab'))?.id ?? 'providers'
  );

  let selectedProviderId = $derived(page.url.searchParams.get('provider'));
  let selectedCard = $derived(providersState.findCard(selectedProviderId));
  let selectedPrefix = $derived(selectedCard ? resolveProviderModelPrefix(selectedCard) : '');
  let selectedModelRows = $derived(selectedCard ? providersState.modelRowsFor(selectedCard) : []);

  let target = $derived(page.url.searchParams.get('target'));
  let highlightedTarget = $state('');
  let navigationKey = $derived(`${page.url.pathname}?${page.url.searchParams.toString()}`);
  let focusedNavigationKey = $state('');
  let toastError = $derived(providersState.formOpen ? '' : providersState.ui.errorMsg);

  function dismissError() {
    if (providersState.ui.errorMsg === toastError) {
      providersState.ui.errorMsg = '';
    }
  }

  function focusTarget(id: string) {
    const element = document.getElementById(id);
    if (!element) return;
    element.scrollIntoView({ block: 'start', behavior: window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth' });
    const focusable = element.querySelector<HTMLElement>('h2, h3, [tabindex]') ?? element;
    if (!focusable.hasAttribute('tabindex')) focusable.setAttribute('tabindex', '-1');
    focusable.focus({ preventScroll: true });
    highlightedTarget = id;
    window.setTimeout(() => { if (highlightedTarget === id) highlightedTarget = ''; }, 900);
  }

  $effect(() => {
    const requested = selectedProviderId ? 'provider-detail-target' : target === 'connections' ? 'provider-connections-target' : '';
    const key = navigationKey;
    if (!requested || providersState.loading || (selectedProviderId && !selectedCard) || focusedNavigationKey === key) return;
    let cancelled = false;
    const observer = new MutationObserver(() => {
      if (cancelled || !document.getElementById(requested)) return;
      observer.disconnect();
      void tick().then(() => { if (!cancelled) { focusTarget(requested); focusedNavigationKey = key; } });
    });
    observer.observe(document.body, { childList: true, subtree: true });
    void tick().then(() => {
      if (!cancelled && document.getElementById(requested)) {
        observer.disconnect();
        focusTarget(requested);
        focusedNavigationKey = key;
      }
    });
    return () => { cancelled = true; observer.disconnect(); };
  });

  onMount(() => {
    void providersState.loadAll();
  });

  // The refusal belongs to the tab it happened on.
  $effect(() => {
    void activeTab;
    providersState.envInUseMsg = '';
  });

  // Cleared on submit and cancel.
  let deletePassword = $state('');

  function cancelNodeDelete() {
    deletePassword = '';
    providersState.cancelNodeDelete();
  }

  async function submitNodeDelete(event: SubmitEvent) {
    event.preventDefault();
    const password = deletePassword;
    deletePassword = '';
    await providersState.confirmNodeDelete(password);
  }

  // Cleared on submit and cancel.
  let envDeletePassword = $state('');

  function cancelEnvDelete() {
    envDeletePassword = '';
    providersState.cancelEnvDelete();
  }

  async function submitEnvDelete(event: SubmitEvent) {
    event.preventDefault();
    const password = envDeletePassword;
    envDeletePassword = '';
    await providersState.confirmEnvDelete(password);
  }

  function switchTab(tab: string) {
    const url = tab === 'providers' ? APP_ROUTES.providers : `${APP_ROUTES.providers}?tab=${tab}`;
    void goto(url, { reset: false });
  }

  function handleTabKeydown(event: KeyboardEvent) {
    const step = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
    if (!step) return;
    event.preventDefault();
    const index = TABS.findIndex((tab) => tab.id === activeTab);
    const next = TABS[(index + step + TABS.length) % TABS.length].id;
    document.getElementById(`providers-tab-${next}`)?.focus();
    switchTab(next);
  }

  function openProvider(id: string) {
    void goto(`${APP_ROUTES.providers}?provider=${encodeURIComponent(id)}`);
  }

  function prefixFor(providerId: string): string {
    const card = providersState.findCard(providerId);
    return card ? resolveProviderModelPrefix(card) : providerId;
  }

  function takenPrefixesFor(excludeProviderId: string | null): string[] {
    const exclude = excludeProviderId?.trim().toLowerCase() ?? '';
    const taken: string[] = [];
    for (const card of providersState.allCards) {
      if (exclude && card.id.toLowerCase() === exclude) continue;
      taken.push(card.id);
      if (card.prefix.trim()) taken.push(card.prefix.trim());
    }
    return taken;
  }

  function changePrefix(providerId: string) {
    providersState.closeConnectionModal();
    openProvider(providerId);
  }

  function backToGrid() {
    void goto(APP_ROUTES.providers);
  }
</script>

<div class="providers-page">
  <SuccessToast message={providersState.ui.notice} ondismiss={() => (providersState.ui.notice = '')} />
  <ErrorToast message={toastError} ondismiss={dismissError} />

  {#if selectedProviderId}
    {#if providersState.loading && !selectedCard}
      <section class="rx-card">
        <p class="rx-muted">Loading provider details…</p>
      </section>
    {:else if selectedCard}
      <div id="provider-detail-target" class:provider-target-highlight={highlightedTarget === 'provider-detail-target'}>
      <ProviderDetailView
        card={selectedCard}
        prefix={selectedPrefix}
        modelRows={selectedModelRows}
        ui={providersState.ui}
        testResults={providersState.testResults}
        lastTest={providersState.providerTestFor(selectedCard)}
        ontoggleProvider={(c, next) => void providersState.toggleProviderActive(c, next)}
        onaddConnection={() => providersState.openAddConnectionModal(selectedCard)}
        oneditConnection={providersState.openEditConnectionModal}
        ondeleteConnection={(id) =>
          void providersState.deleteConnection(
            id,
            selectedCard.connections.find((conn) => conn.id === id)?.name
          )}
        onreorderConnection={(id, dir) =>
          void providersState.reorderConnection(selectedCard.id, selectedCard.connections, id, dir)}
        ontestConnection={(id) =>
          void providersState.testConnection(
            id,
            selectedCard.connections.find((conn) => conn.id === id)?.name
          )}
        ontestAllConnections={() => void providersState.testAllConnections(selectedCard.id, selectedCard.connections)}
        ontoggleConnection={(conn, next) => void providersState.toggleConnectionActive(conn, next)}
        oneditNode={providersState.openEditNodeModal}
        ontestNode={(id) => void providersState.testNode(id, selectedCard.node?.name)}
        ondeleteNode={(id) =>
          void providersState.deleteNode(id, selectedCard.node?.name, () => {
            if (selectedProviderId === id) backToGrid();
          })}
        onaddModel={(modelInput) => providersState.addModel(selectedPrefix, modelInput, selectedModelRows)}
        ondeleteModel={(aliasKey) => void providersState.deleteModel(aliasKey)}
        ondeleteModels={(aliases, cleanupReferences) =>
          providersState.deleteModels(selectedCard.id, aliases, cleanupReferences)}
        onloadModelReferences={providersState.loadModelReferences}
        modelMeta={providersState.modelMeta}
        onfetchModels={(connId) =>
          providersState.fetchImportable(selectedCard.id, connId, selectedPrefix, selectedModelRows)}
        onimportModels={(items) => providersState.importModels(selectedCard.id, items)}
        ontestModel={providersState.testModel}
        onprobeModel={providersState.probeModel}
        onrefreshModels={providersState.refreshModels}
        onsavePrefix={(prefix) => providersState.savePrefix(selectedCard.id, prefix)}
      />
      </div>
    {:else}
      <section class="rx-card empty-connections">
        <p class="empty-title">Provider "{selectedProviderId}" not found</p>
        <p class="rx-muted">It may have been deleted or not configured yet.</p>
        <Button size="sm" onclick={backToGrid}>Back to Providers</Button>
      </section>
    {/if}
  {:else}
    <div class="providers-tabs" role="tablist" aria-label="Providers page sections">
      {#each TABS as tab (tab.id)}
        <Button
          role="tab"
          id={`providers-tab-${tab.id}`}
          aria-controls="providers-tabpanel"
          aria-selected={activeTab === tab.id}
          tabindex={activeTab === tab.id ? 0 : -1}
          onkeydown={handleTabKeydown}
          class={activeTab === tab.id ? 'providers-tab-btn active' : 'providers-tab-btn'}
          onclick={() => switchTab(tab.id)}
        >
          {tab.label}
        </Button>
      {/each}
    </div>

    <div
      class="providers-tabpanel"
      id="providers-tabpanel"
      role="tabpanel"
      aria-labelledby={`providers-tab-${activeTab}`}
    >
      {#if activeTab === 'environment'}
        <EnvironmentView
          vars={providersState.envVars}
          loading={providersState.envLoading}
          loadError={providersState.envLoadError}
          inUseMsg={providersState.envInUseMsg}
          ui={providersState.ui}
          onload={() => void providersState.loadEnvVars()}
          onadd={() => providersState.openEnvForm(null)}
          onedit={providersState.openEnvForm}
          ondelete={(name) => void providersState.deleteEnvVar(name)}
        />
      {:else}
      <div id="provider-connections-target" class:provider-target-highlight={highlightedTarget === 'provider-connections-target'}>
      <ProvidersCatalogView
        nodesOnly={activeTab === 'nodes'}
        catalog={providersState.catalog}
        loading={providersState.loading}
        testResults={providersState.testResults}
        modelCount={(card) => providersState.modelRowsFor(card).length}
        showAllApiKey={providersState.showAllApiKey}
        onopenProvider={openProvider}
        onaddConnection={(card) => providersState.openAddConnectionModal(card)}
        onaddNode={providersState.openAddNodeModal}
        ontoggleShowAllApiKey={providersState.toggleShowAllApiKey}
      />
      </div>
      {/if}
    </div>
  {/if}

  <ModalDialog
    placement="drawer"
    open={providersState.showConnectionModal}
    title={providersState.editingConn ? 'Edit connection' : 'Add connection'}
    subtitle={providersState.editingConn
      ? (providersState.findCard(providersState.editingConn.provider)?.name ??
        providersState.editingConn.provider)
      : ''}
    onclose={providersState.closeConnectionModal}
    closeDisabled={providersState.connectionSaving}
  >
    {#if !providersState.editingConn}
      <ol class="drawer-steps">
        <li aria-current={providersState.connectionStep === 'pick' ? 'step' : undefined}>1 Provider</li>
        <li aria-current={providersState.connectionStep === 'details' ? 'step' : undefined}>2 Details</li>
      </ol>
    {/if}
    {#if providersState.connectionStep === 'pick'}
      <ProviderPicker
        cards={providersState.allCards}
        onpick={providersState.pickConnectionProvider}
        onaddNode={(type) => {
          providersState.closeConnectionModal();
          providersState.openAddNodeModal(type);
        }}
      />
    {/if}
    <!-- Stays mounted behind the provider step, so Back and Change keep the typed input. -->
    {#if providersState.connectionStep === 'details' || providersState.connectionDefaultProvider}
      <div class="drawer-form-host" hidden={providersState.connectionStep === 'pick'}>
      <ProviderConnectionForm
        editing={providersState.editingConn}
        defaultProvider={providersState.connectionDefaultProvider}
        defaultBaseUrl={providersState.connectionDefaultBaseUrl}
        providerOptions={providersState.providerFormOptions}
        pickedCard={providersState.findCard(providersState.connectionDefaultProvider ?? null)}
        saving={providersState.connectionSaving}
        errorMsg={providersState.envForm ? '' : providersState.ui.errorMsg}
        envVars={providersState.envVars}
        envLoading={providersState.envLoading}
        envLoadError={providersState.envLoadError}
        oncreateVariable={() => providersState.openEnvForm(null)}
        onback={providersState.backToProviderPick}
        onsubmitConnection={providersState.saveConnection}
        oncancel={providersState.closeConnectionModal}
        {prefixFor}
        {takenPrefixesFor}
        cardFor={(id) => providersState.findCard(id)}
        onchangePrefix={changePrefix}
      />
      </div>
    {/if}
  </ModalDialog>

  <ModalDialog
    placement="drawer"
    open={providersState.showNodeModal}
    title={providersState.editingNode ? `Edit Node (${providersState.editingNode.name})` : 'Add Provider Node'}
    onclose={providersState.closeNodeModal}
    closeDisabled={providersState.nodeSaving}
  >
    <ProviderNodeForm
      editing={providersState.editingNode}
      defaultType={providersState.defaultNodeType}
      takenPrefixes={takenPrefixesFor(providersState.editingNode?.id ?? null)}
      saving={providersState.nodeSaving}
      errorMsg={providersState.ui.errorMsg}
      onsubmitNode={providersState.saveNode}
      oncancel={providersState.closeNodeModal}
    />
  </ModalDialog>

  <ModalDialog
    open={providersState.envForm !== null}
    title={providersState.envForm?.name
      ? `Set new value (${providersState.envForm.name})`
      : 'Add variable'}
    onclose={providersState.closeEnvForm}
    closeDisabled={providersState.envSaving}
  >
    {#if providersState.envForm}
      <EnvVarForm
        editingName={providersState.envForm.name}
        saving={providersState.envSaving}
        errorMsg={providersState.ui.errorMsg}
        onsubmitVar={providersState.saveEnvVar}
        oncancel={providersState.closeEnvForm}
      />
    {/if}
  </ModalDialog>

  <ModalDialog
    open={providersState.envDelete !== null}
    title={`Delete ${providersState.envDelete?.name ?? 'variable'}`}
    onclose={cancelEnvDelete}
    closeDisabled={providersState.envDeleting}
  >
    {#if providersState.envDelete}
      <form class="rx-form-grid" onsubmit={submitEnvDelete}>
        <div class="span-all">
          <ReauthPasswordField
            bind:value={envDeletePassword}
            reason={providersState.envDelete.step.reason}
            error={providersState.envDelete.step.error}
            disabled={providersState.envDeleting}
          />
        </div>
        <div class="rx-actions rx-modal-actions span-all">
          <div class="rx-modal-actions-right">
            <Button variant="secondary" disabled={providersState.envDeleting} onclick={cancelEnvDelete}>
              Cancel
            </Button>
            <Button variant="danger" type="submit" loading={providersState.envDeleting}>
              Delete variable
            </Button>
          </div>
        </div>
      </form>
    {/if}
  </ModalDialog>

  <ModalDialog
    open={providersState.nodeDelete !== null}
    title="Delete Provider Node"
    onclose={cancelNodeDelete}
    closeDisabled={providersState.nodeDeleting}
  >
    {#if providersState.nodeDelete}
      <form class="rx-form-grid" onsubmit={submitNodeDelete}>
        <div class="span-all">
          <ReauthPasswordField
            bind:value={deletePassword}
            reason={providersState.nodeDelete.step.reason}
            error={providersState.nodeDelete.step.error}
            disabled={providersState.nodeDeleting}
          />
        </div>
        <div class="rx-actions rx-modal-actions span-all">
          <div class="rx-modal-actions-right">
            <Button variant="secondary" disabled={providersState.nodeDeleting} onclick={cancelNodeDelete}>
              Cancel
            </Button>
            <Button variant="danger" type="submit" loading={providersState.nodeDeleting}>
              Delete Node
            </Button>
          </div>
        </div>
      </form>
    {/if}
  </ModalDialog>
</div>
