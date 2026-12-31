<script lang="ts">
  import { onMount, tick } from 'svelte';
  import { afterNavigate, goto } from '$app/navigation';
  import { page } from '$app/state';
  import { Layers, Tag } from '@lucide/svelte';
  import { APP_ROUTES } from '../../../lib/routes';
  import Button from '../../dashboard/components/Button.svelte';
  import ErrorToast from '../../dashboard/ui/ErrorToast.svelte';
  import SuccessToast from '../../dashboard/ui/SuccessToast.svelte';
  import { ModelsState } from '../state/models-state.svelte';
  import AliasFormModal from './AliasFormModal.svelte';
  import AliasesTab from './AliasesTab.svelte';
  import ComboFormModal from './ComboFormModal.svelte';
  import CombosTab from './CombosTab.svelte';
  import './ModelsPage.css';

  type PageTab = 'combos' | 'aliases';

  const modelsState = new ModelsState();

  let activeTab: PageTab = $derived(
    page.url.searchParams.get('tab') === 'aliases' ? 'aliases' : 'combos'
  );

  let highlightTarget = $state('');
  let navigation = $state(0);
  let focusedNavigation = -1;
  let toastError = $derived(modelsState.ui.errorMsg);

  function dismissError() {
    if (modelsState.ui.errorMsg === toastError) {
      modelsState.ui.errorMsg = '';
    }
  }

  afterNavigate(() => {
    navigation += 1;
    highlightTarget = '';
  });

  $effect(() => {
    if (!highlightTarget) return;
    const timer = window.setTimeout(() => { highlightTarget = ''; }, 900);
    return () => window.clearTimeout(timer);
  });

  $effect(() => {
    const current = navigation;
    const parameter = activeTab === 'aliases' ? 'alias' : 'combo';
    const id = page.url.searchParams.get(parameter);
    if (!id || modelsState.loading || focusedNavigation === current) return;
    const targetId = `${parameter}-${id}`;
    let cancelled = false;
    void tick().then(() => {
      if (cancelled) return;
      const row = document.getElementById(targetId);
      if (!row) return;
      focusedNavigation = current;
      row.tabIndex = -1;
      row.focus({ preventScroll: true });
      row.scrollIntoView({
        block: 'center',
        behavior: window.matchMedia('(prefers-reduced-motion: reduce)').matches ? 'auto' : 'smooth'
      });
      highlightTarget = targetId;
    });
    return () => { cancelled = true; };
  });

  onMount(() => {
    void modelsState.loadAll();
  });

  function switchTab(tab: PageTab) {
    const url = tab === 'aliases' ? `${APP_ROUTES.models}?tab=aliases` : APP_ROUTES.models;
    void goto(url);
  }
</script>

<div class="models-page">
  <SuccessToast message={modelsState.ui.notice} ondismiss={() => (modelsState.ui.notice = '')} />
  <ErrorToast message={toastError} ondismiss={dismissError} />

  <div class="combos-tabs" role="tablist" aria-label="Combos and Model Alias sections">
    <Button
      role="tab"
      aria-selected={activeTab === 'combos'}
      class={activeTab === 'combos' ? 'combos-tab-btn active' : 'combos-tab-btn'}
      onclick={() => switchTab('combos')}
    >
      <Layers size={15} />
      <span>Combos</span>
      <span class="rx-badge">{modelsState.combos.length}</span>
    </Button>
    <Button
      role="tab"
      aria-selected={activeTab === 'aliases'}
      class={activeTab === 'aliases' ? 'combos-tab-btn active' : 'combos-tab-btn'}
      onclick={() => switchTab('aliases')}
    >
      <Tag size={15} />
      <span>Model Alias</span>
      <span class="rx-badge">{modelsState.allAliasEntries.length}</span>
    </Button>
  </div>

  {#if activeTab === 'combos'}
    <CombosTab
      combos={modelsState.combos}
      knownModels={modelsState.knownModels}
      highlightedId={highlightTarget.startsWith('combo-') ? highlightTarget.slice(6) : null}
      loading={modelsState.loading}
      ui={modelsState.ui}
      oncreate={modelsState.openCreateCombo}
      onedit={modelsState.openEditCombo}
      onstrategyChange={(c, next) => void modelsState.changeComboStrategy(c, next)}
      ondelete={(id) => void modelsState.deleteCombo(id)}
      ondeleteSelected={(ids) => void modelsState.deleteSelectedCombos(ids)}
    />
  {:else}
    <AliasesTab
      entries={modelsState.allAliasEntries}
      knownModels={modelsState.knownModels}
      highlightedAlias={highlightTarget.startsWith('alias-') ? highlightTarget.slice(6) : null}
      loading={modelsState.loading}
      ui={modelsState.ui}
      oncreate={modelsState.openCreateAlias}
      onedit={modelsState.openEditAlias}
      ondelete={(alias) => void modelsState.deleteAlias(alias)}
      ondeleteSelected={(names) => void modelsState.deleteSelectedAliases(names)}
    />
  {/if}

  <ComboFormModal
    open={modelsState.showComboModal}
    editing={modelsState.editingCombo}
    knownModels={modelsState.knownModels}
    saving={modelsState.comboSaving}
    onsubmitCombo={modelsState.saveCombo}
    onclose={modelsState.closeComboModal}
  />

  <AliasFormModal
    open={modelsState.showAliasModal}
    editing={modelsState.editingAlias}
    knownModels={modelsState.knownModels}
    saving={modelsState.aliasSaving}
    onsubmitAlias={modelsState.saveAlias}
    onclose={modelsState.closeAliasModal}
  />
</div>
