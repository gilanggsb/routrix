<script lang="ts">
  import { onMount } from 'svelte';
  import { Layers, Plus, Search, Trash2 } from '@lucide/svelte';
  import type { ComboItem } from '../../../lib/api-client';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    deleteAliasAction,
    deleteComboAction,
    deleteSelectedCombosAction,
    filterCombos,
    saveAliasAction,
    saveComboAction,
    updateComboStrategyAction
  } from '../logic/models';
  import { fetchModelsAndCombos, type ComboPayload } from '../services/models-api';
  import ComboFormModal from './ComboFormModal.svelte';
  import ComboRow from './ComboRow.svelte';
  import ModelAliasForm from './ModelAliasForm.svelte';
  import ModelAliasTable from './ModelAliasTable.svelte';
  import './ModelsPage.css';

  let aliases: Record<string, string> = $state({});
  let combos: ComboItem[] = $state([]);
  let loading = $state(true);
  let ui = $state(createActionState());

  let searchQuery = $state('');
  let selectedIds: string[] = $state([]);

  let showComboModal = $state(false);
  let editingCombo: ComboItem | null = $state(null);

  let filteredCombos = $derived(filterCombos(combos, searchQuery));
  let visibleSelectedIds = $derived(
    selectedIds.filter((id) => filteredCombos.some((c) => c.id === id))
  );
  let allVisibleSelected = $derived(
    filteredCombos.length > 0 && visibleSelectedIds.length === filteredCombos.length
  );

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

  function openCreateComboModal() {
    editingCombo = null;
    showComboModal = true;
  }

  function openEditComboModal(combo: ComboItem) {
    editingCombo = combo;
    showComboModal = true;
  }

  function toggleSelectAll(checked: boolean) {
    selectedIds = checked ? filteredCombos.map((c) => c.id) : [];
  }

  function toggleSelectOne(id: string, checked: boolean) {
    if (checked) {
      if (!selectedIds.includes(id)) selectedIds = [...selectedIds, id];
    } else {
      selectedIds = selectedIds.filter((item) => item !== id);
    }
  }

  async function handleSaveAlias(alias: string, model: string): Promise<boolean> {
    const res = await saveAliasAction(ui, alias, model, loadAll);
    return res.ok;
  }

  async function handleDeleteAlias(alias: string) {
    await deleteAliasAction(ui, alias, loadAll);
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
      selectedIds = selectedIds.filter((item) => item !== id);
      if (editingCombo?.id === id) {
        editingCombo = null;
        showComboModal = false;
      }
      await loadAll();
    });
  }

  async function handleDeleteSelected() {
    const idsToDelete = [...visibleSelectedIds];
    selectedIds = [];
    await deleteSelectedCombosAction(ui, idsToDelete, loadAll);
  }
</script>

<div class="models-page">
  <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />

  <!-- Combos Top Intro & Actions -->
  <section class="combos-header-bar">
    <div class="combos-strategy-guide">
      <p>Group models under one name, then pick a strategy per combo:</p>
      <ul>
        <li><strong>Fallback</strong> — tries models in order (next on failure)</li>
        <li><strong>Round Robin</strong> — rotates models across requests to spread load</li>
      </ul>
    </div>

    <div class="combos-toolbar">
      <div class="combos-search-wrap">
        <Search size={15} class="combos-search-icon" />
        <input
          type="search"
          class="combos-search-input"
          bind:value={searchQuery}
          placeholder="Search combos..."
          aria-label="Search combos"
        />
      </div>
      <button
        type="button"
        class="rx-btn small"
        disabled={ui.busy}
        onclick={openCreateComboModal}
      >
        <Plus size={15} />
        <span>Create Combo</span>
      </button>
    </div>
  </section>

  {#if loading}
    <section class="rx-card">
      <p class="rx-muted">Loading combos…</p>
    </section>
  {:else if filteredCombos.length === 0}
    <section class="rx-card combos-empty-state">
      <div class="combos-empty-icon">
        <Layers size={24} />
      </div>
      <p class="combos-empty-title">
        {combos.length === 0 ? 'No combos created yet' : 'No combos match your search'}
      </p>
      <p class="rx-muted">
        {combos.length === 0
          ? 'Group multiple models into a single combo name with ordered fallback or round-robin routing.'
          : 'Try clearing or adjusting your search query.'}
      </p>
      {#if combos.length === 0}
        <button type="button" class="rx-btn small" onclick={openCreateComboModal}>
          <Plus size={15} />
          <span>Create Combo</span>
        </button>
      {/if}
    </section>
  {:else}
    <div class="combos-list-wrap">
      <div class="combos-select-bar">
        <label class="combos-select-all">
          <input
            type="checkbox"
            checked={allVisibleSelected}
            disabled={ui.busy}
            onchange={(event) => toggleSelectAll(event.currentTarget.checked)}
          />
          <span>Select all ({filteredCombos.length})</span>
        </label>

        {#if visibleSelectedIds.length > 0}
          <button
            type="button"
            class="rx-btn danger small"
            disabled={ui.busy}
            onclick={() => void handleDeleteSelected()}
          >
            <Trash2 size={14} />
            <span>
              {allVisibleSelected
                ? `Delete All (${visibleSelectedIds.length})`
                : `Delete Selected (${visibleSelectedIds.length})`}
            </span>
          </button>
        {/if}
      </div>

      <div class="combos-list">
        {#each filteredCombos as combo (combo.id)}
          <ComboRow
            {combo}
            selected={visibleSelectedIds.includes(combo.id)}
            busy={ui.busy}
            ontoggleSelect={toggleSelectOne}
            onstrategyChange={(c, next) => void handleStrategyChange(c, next)}
            onedit={openEditComboModal}
            ondelete={(id) => void handleDeleteCombo(id)}
          />
        {/each}
      </div>
    </div>
  {/if}

  <!-- Secondary Model Aliases Section (T0.10) -->
  <div class="rx-grid cols-2">
    <ModelAliasForm busy={ui.busy} onsubmitAlias={handleSaveAlias} />
    <ModelAliasTable {aliases} {loading} ondelete={(alias) => void handleDeleteAlias(alias)} />
  </div>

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
</div>
