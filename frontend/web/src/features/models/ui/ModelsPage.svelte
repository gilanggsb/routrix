<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { Layers, Tag } from '@lucide/svelte';
  import { APP_ROUTES } from '../../../lib/routes';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { ModelsState } from '../state/models-state.svelte';
  import AliasFormModal from './AliasFormModal.svelte';
  import AliasesTab from './AliasesTab.svelte';
  import ComboFormModal from './ComboFormModal.svelte';
  import CombosTab from './CombosTab.svelte';
  import './ModelsPage.css';

  type PageTab = 'combos' | 'aliases';

  const state = new ModelsState();

  let activeTab: PageTab = $derived(
    page.url.searchParams.get('tab') === 'aliases' ? 'aliases' : 'combos'
  );

  onMount(() => {
    void state.loadAll();
  });

  function switchTab(tab: PageTab) {
    const url = tab === 'aliases' ? `${APP_ROUTES.models}?tab=aliases` : APP_ROUTES.models;
    void goto(url);
  }
</script>

<div class="models-page">
  <StatusBanner errorMsg={state.ui.errorMsg} notice={state.ui.notice} />

  <div class="combos-tabs" role="tablist" aria-label="Combos and Model Alias sections">
    <button
      type="button"
      role="tab"
      aria-selected={activeTab === 'combos'}
      class="combos-tab-btn"
      class:active={activeTab === 'combos'}
      onclick={() => switchTab('combos')}
    >
      <Layers size={15} />
      <span>Combos</span>
      <span class="rx-badge">{state.combos.length}</span>
    </button>
    <button
      type="button"
      role="tab"
      aria-selected={activeTab === 'aliases'}
      class="combos-tab-btn"
      class:active={activeTab === 'aliases'}
      onclick={() => switchTab('aliases')}
    >
      <Tag size={15} />
      <span>Model Alias</span>
      <span class="rx-badge">{state.allAliasEntries.length}</span>
    </button>
  </div>

  {#if activeTab === 'combos'}
    <CombosTab
      combos={state.combos}
      loading={state.loading}
      busy={state.ui.busy}
      oncreate={state.openCreateCombo}
      onedit={state.openEditCombo}
      onstrategyChange={(c, next) => void state.changeComboStrategy(c, next)}
      ondelete={(id) => void state.deleteCombo(id)}
      ondeleteSelected={(ids) => void state.deleteSelectedCombos(ids)}
    />
  {:else}
    <AliasesTab
      entries={state.allAliasEntries}
      loading={state.loading}
      busy={state.ui.busy}
      oncreate={state.openCreateAlias}
      onedit={state.openEditAlias}
      ondelete={(alias) => void state.deleteAlias(alias)}
      ondeleteSelected={(names) => void state.deleteSelectedAliases(names)}
    />
  {/if}

  <ComboFormModal
    open={state.showComboModal}
    editing={state.editingCombo}
    busy={state.ui.busy}
    onsubmitCombo={state.saveCombo}
    onclose={state.closeComboModal}
  />

  <AliasFormModal
    open={state.showAliasModal}
    editing={state.editingAlias}
    busy={state.ui.busy}
    onsubmitAlias={state.saveAlias}
    onclose={state.closeAliasModal}
  />
</div>
