<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { Layers, Tag } from '@lucide/svelte';
  import type { ComboItem } from '../../../lib/api-client';
  import { APP_ROUTES } from '../../../lib/routes';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    aliasEntriesFromRecord,
    deleteAliasAction,
    deleteComboAction,
    deleteSelectedAliasesAction,
    deleteSelectedCombosAction,
    saveAliasAction,
    saveComboAction,
    updateComboStrategyAction,
    type AliasEntry
  } from '../logic/models';
  import { fetchModelsAndCombos, type ComboPayload } from '../services/models-api';
  import AliasFormModal from './AliasFormModal.svelte';
  import AliasesTab from './AliasesTab.svelte';
  import ComboFormModal from './ComboFormModal.svelte';
  import CombosTab from './CombosTab.svelte';
  import './ModelsPage.css';

  type PageTab = 'combos' | 'aliases';

  let aliases: Record<string, string> = $state({});
  let combos: ComboItem[] = $state([]);
  let loading = $state(true);
  let ui = $state(createActionState());

  let showComboModal = $state(false);
  let editingCombo: ComboItem | null = $state(null);

  let showAliasModal = $state(false);
  let editingAlias: AliasEntry | null = $state(null);

  let activeTab: PageTab = $derived(
    page.url.searchParams.get('tab') === 'aliases' ? 'aliases' : 'combos'
  );
  let allAliasEntries = $derived(aliasEntriesFromRecord(aliases));

  async function loadAll() {
    loading = true;
    const result = await fetchModelsAndCombos();
    loading = false;
    aliases = result.aliases;
    combos = result.combos;
    if (result.error) ui.errorMsg = result.error;
  }

  onMount(() => {
    void loadAll();
  });

  function switchTab(tab: PageTab) {
    const url = tab === 'aliases' ? `${APP_ROUTES.models}?tab=aliases` : APP_ROUTES.models;
    void goto(url);
  }

  async function handleSaveAlias(
    previousAlias: string | null,
    alias: string,
    model: string
  ): Promise<boolean> {
    const res = await saveAliasAction(ui, previousAlias, alias, model, async () => {
      showAliasModal = false;
      editingAlias = null;
      await loadAll();
    });
    return res.ok;
  }

  async function handleDeleteAlias(alias: string) {
    await deleteAliasAction(ui, alias, async () => {
      if (editingAlias?.alias === alias) {
        editingAlias = null;
        showAliasModal = false;
      }
      await loadAll();
    });
  }

  async function handleSaveCombo(payload: ComboPayload): Promise<boolean> {
    const res = await saveComboAction(ui, editingCombo?.id ?? null, payload, async () => {
      showComboModal = false;
      editingCombo = null;
      await loadAll();
    });
    return res.ok;
  }

  async function handleStrategyChange(combo: ComboItem, nextKind: string) {
    if (combo.kind === nextKind) return;
    await updateComboStrategyAction(ui, combo, nextKind, loadAll);
  }

  async function handleDeleteCombo(id: string) {
    await deleteComboAction(ui, id, async () => {
      if (editingCombo?.id === id) {
        editingCombo = null;
        showComboModal = false;
      }
      await loadAll();
    });
  }
</script>

<div class="models-page">
  <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />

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
      <span class="rx-badge">{combos.length}</span>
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
      <span class="rx-badge">{allAliasEntries.length}</span>
    </button>
  </div>

  {#if activeTab === 'combos'}
    <CombosTab
      {combos}
      {loading}
      busy={ui.busy}
      oncreate={() => {
        editingCombo = null;
        showComboModal = true;
      }}
      onedit={(combo) => {
        editingCombo = combo;
        showComboModal = true;
      }}
      onstrategyChange={(c, next) => void handleStrategyChange(c, next)}
      ondelete={(id) => void handleDeleteCombo(id)}
      ondeleteSelected={(ids) => void deleteSelectedCombosAction(ui, ids, loadAll)}
    />
  {:else}
    <AliasesTab
      entries={allAliasEntries}
      {loading}
      busy={ui.busy}
      oncreate={() => {
        editingAlias = null;
        showAliasModal = true;
      }}
      onedit={(entry) => {
        editingAlias = entry;
        showAliasModal = true;
      }}
      ondelete={(alias) => void handleDeleteAlias(alias)}
      ondeleteSelected={(names) => void deleteSelectedAliasesAction(ui, names, loadAll)}
    />
  {/if}

  <ComboFormModal
    open={showComboModal}
    editing={editingCombo}
    busy={ui.busy}
    onsubmitCombo={handleSaveCombo}
    onclose={() => {
      showComboModal = false;
      editingCombo = null;
    }}
  />

  <AliasFormModal
    open={showAliasModal}
    editing={editingAlias}
    busy={ui.busy}
    onsubmitAlias={handleSaveAlias}
    onclose={() => {
      showAliasModal = false;
      editingAlias = null;
    }}
  />
</div>
