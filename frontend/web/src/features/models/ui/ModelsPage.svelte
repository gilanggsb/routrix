<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { Layers, Plus, Search, Tag, Trash2 } from '@lucide/svelte';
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
    filterAliases,
    filterCombos,
    saveAliasAction,
    saveComboAction,
    updateComboStrategyAction,
    type AliasEntry
  } from '../logic/models';
  import { fetchModelsAndCombos, type ComboPayload } from '../services/models-api';
  import AliasFormModal from './AliasFormModal.svelte';
  import AliasRow from './AliasRow.svelte';
  import ComboFormModal from './ComboFormModal.svelte';
  import ComboRow from './ComboRow.svelte';
  import './ModelsPage.css';

  type PageTab = 'combos' | 'aliases';

  let aliases: Record<string, string> = $state({});
  let combos: ComboItem[] = $state([]);
  let loading = $state(true);
  let ui = $state(createActionState());

  let searchQuery = $state('');
  let aliasSearchQuery = $state('');
  let selectedComboIds: string[] = $state([]);
  let selectedAliasNames: string[] = $state([]);

  let showComboModal = $state(false);
  let editingCombo: ComboItem | null = $state(null);

  let showAliasModal = $state(false);
  let editingAlias: AliasEntry | null = $state(null);

  let activeTab: PageTab = $derived(
    page.url.searchParams.get('tab') === 'aliases' ? 'aliases' : 'combos'
  );

  let filteredCombos = $derived(filterCombos(combos, searchQuery));
  let visibleSelectedComboIds = $derived(
    selectedComboIds.filter((id) => filteredCombos.some((c) => c.id === id))
  );
  let allCombosSelected = $derived(
    filteredCombos.length > 0 && visibleSelectedComboIds.length === filteredCombos.length
  );

  let allAliasEntries = $derived(aliasEntriesFromRecord(aliases));
  let filteredAliases = $derived(filterAliases(allAliasEntries, aliasSearchQuery));
  let visibleSelectedAliasNames = $derived(
    selectedAliasNames.filter((name) => filteredAliases.some((a) => a.alias === name))
  );
  let allAliasesSelected = $derived(
    filteredAliases.length > 0 && visibleSelectedAliasNames.length === filteredAliases.length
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

  function switchTab(tab: PageTab) {
    const url = tab === 'aliases' ? `${APP_ROUTES.models}?tab=aliases` : APP_ROUTES.models;
    void goto(url);
  }

  function openCreateComboModal() {
    editingCombo = null;
    showComboModal = true;
  }

  function openEditComboModal(combo: ComboItem) {
    editingCombo = combo;
    showComboModal = true;
  }

  function openCreateAliasModal() {
    editingAlias = null;
    showAliasModal = true;
  }

  function openEditAliasModal(entry: AliasEntry) {
    editingAlias = entry;
    showAliasModal = true;
  }

  function toggleSelectAllCombos(checked: boolean) {
    selectedComboIds = checked ? filteredCombos.map((c) => c.id) : [];
  }

  function toggleSelectOneCombo(id: string, checked: boolean) {
    selectedComboIds = checked
      ? (selectedComboIds.includes(id) ? selectedComboIds : [...selectedComboIds, id])
      : selectedComboIds.filter((item) => item !== id);
  }

  function toggleSelectAllAliases(checked: boolean) {
    selectedAliasNames = checked ? filteredAliases.map((a) => a.alias) : [];
  }

  function toggleSelectOneAlias(alias: string, checked: boolean) {
    selectedAliasNames = checked
      ? (selectedAliasNames.includes(alias) ? selectedAliasNames : [...selectedAliasNames, alias])
      : selectedAliasNames.filter((item) => item !== alias);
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
      selectedAliasNames = selectedAliasNames.filter((item) => item !== alias);
      if (editingAlias?.alias === alias) {
        editingAlias = null;
        showAliasModal = false;
      }
      await loadAll();
    });
  }

  async function handleDeleteSelectedAliases() {
    const toDelete = [...visibleSelectedAliasNames];
    selectedAliasNames = [];
    await deleteSelectedAliasesAction(ui, toDelete, loadAll);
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
      selectedComboIds = selectedComboIds.filter((item) => item !== id);
      if (editingCombo?.id === id) {
        editingCombo = null;
        showComboModal = false;
      }
      await loadAll();
    });
  }

  async function handleDeleteSelectedCombos() {
    const idsToDelete = [...visibleSelectedComboIds];
    selectedComboIds = [];
    await deleteSelectedCombosAction(ui, idsToDelete, loadAll);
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
    <div class="combos-header-bar" role="tabpanel" aria-label="Combos">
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
    </div>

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
              checked={allCombosSelected}
              disabled={ui.busy}
              onchange={(event) => toggleSelectAllCombos(event.currentTarget.checked)}
            />
            <span>Select all ({filteredCombos.length})</span>
          </label>

          {#if visibleSelectedComboIds.length > 0}
            <button
              type="button"
              class="rx-btn danger small"
              disabled={ui.busy}
              onclick={() => void handleDeleteSelectedCombos()}
            >
              <Trash2 size={14} />
              <span>
                {allCombosSelected
                  ? `Delete All (${visibleSelectedComboIds.length})`
                  : `Delete Selected (${visibleSelectedComboIds.length})`}
              </span>
            </button>
          {/if}
        </div>

        <div class="combos-list">
          {#each filteredCombos as combo (combo.id)}
            <ComboRow
              {combo}
              selected={visibleSelectedComboIds.includes(combo.id)}
              busy={ui.busy}
              ontoggleSelect={toggleSelectOneCombo}
              onstrategyChange={(c, next) => void handleStrategyChange(c, next)}
              onedit={openEditComboModal}
              ondelete={(id) => void handleDeleteCombo(id)}
            />
          {/each}
        </div>
      </div>
    {/if}
  {:else}
    <div class="combos-header-bar" role="tabpanel" aria-label="Model Alias">
      <div class="combos-strategy-guide">
        <p>Map a short alias name to any combo or provider model:</p>
        <ul>
          <li><strong>Example</strong> — calling <code>gpt-5-luna</code> routes to <code>weize/wz/gpt-6-luna</code></li>
          <li><strong>Chaining</strong> — aliases resolve up to 5 hops before combo expansion</li>
        </ul>
      </div>

      <div class="combos-toolbar">
        <div class="combos-search-wrap">
          <Search size={15} class="combos-search-icon" />
          <input
            type="search"
            class="combos-search-input"
            bind:value={aliasSearchQuery}
            placeholder="Search aliases..."
            aria-label="Search aliases"
          />
        </div>
        <button
          type="button"
          class="rx-btn small"
          disabled={ui.busy}
          onclick={openCreateAliasModal}
        >
          <Plus size={15} />
          <span>Create Alias</span>
        </button>
      </div>
    </div>

    {#if loading}
      <section class="rx-card">
        <p class="rx-muted">Loading aliases…</p>
      </section>
    {:else if filteredAliases.length === 0}
      <section class="rx-card combos-empty-state">
        <div class="combos-empty-icon">
          <Tag size={24} />
        </div>
        <p class="combos-empty-title">
          {allAliasEntries.length === 0 ? 'No model aliases yet' : 'No aliases match your search'}
        </p>
        <p class="rx-muted">
          {allAliasEntries.length === 0
            ? 'Create a shortcut alias so clients can use short model names for any provider model or combo.'
            : 'Try clearing or adjusting your search query.'}
        </p>
        {#if allAliasEntries.length === 0}
          <button type="button" class="rx-btn small" onclick={openCreateAliasModal}>
            <Plus size={15} />
            <span>Create Alias</span>
          </button>
        {/if}
      </section>
    {:else}
      <div class="combos-list-wrap">
        <div class="combos-select-bar">
          <label class="combos-select-all">
            <input
              type="checkbox"
              checked={allAliasesSelected}
              disabled={ui.busy}
              onchange={(event) => toggleSelectAllAliases(event.currentTarget.checked)}
            />
            <span>Select all ({filteredAliases.length})</span>
          </label>

          {#if visibleSelectedAliasNames.length > 0}
            <button
              type="button"
              class="rx-btn danger small"
              disabled={ui.busy}
              onclick={() => void handleDeleteSelectedAliases()}
            >
              <Trash2 size={14} />
              <span>
                {allAliasesSelected
                  ? `Delete All (${visibleSelectedAliasNames.length})`
                  : `Delete Selected (${visibleSelectedAliasNames.length})`}
              </span>
            </button>
          {/if}
        </div>

        <div class="combos-list">
          {#each filteredAliases as entry (entry.alias)}
            <AliasRow
              {entry}
              selected={visibleSelectedAliasNames.includes(entry.alias)}
              busy={ui.busy}
              ontoggleSelect={toggleSelectOneAlias}
              onedit={openEditAliasModal}
              ondelete={(alias) => void handleDeleteAlias(alias)}
            />
          {/each}
        </div>
      </div>
    {/if}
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
