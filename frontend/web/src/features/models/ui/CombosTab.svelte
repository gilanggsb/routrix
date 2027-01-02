<script lang="ts">
  import { Layers, Plus } from '@lucide/svelte';
  import type { ComboItem } from '../../../lib/api-client';
  import type { ActionState } from '../../dashboard/logic/action-runner';
  import { isPending } from '../../dashboard/logic/action-runner';
  import BulkSelectBar from '../../dashboard/components/BulkSelectBar.svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import SearchInput from '../../dashboard/components/SearchInput.svelte';
  import {
    BULK_COMBOS_KEY,
    comboDeleteKey,
    filterCombos,
    isComboListLocked,
    isComboRowLocked
  } from '../logic/models';
  import ComboRow from './ComboRow.svelte';

  interface Props {
    combos: ReadonlyArray<ComboItem>;
    knownModels?: ReadonlySet<string>;
    loading: boolean;
    ui: ActionState;
    oncreate: () => void;
    onedit: (combo: ComboItem) => void;
    onstrategyChange: (combo: ComboItem, nextKind: string) => void;
    ondelete: (id: string) => void;
    ondeleteSelected: (ids: string[]) => void;
    highlightedId?: string | null;
  }

  let {
    combos,
    knownModels = new Set<string>(),
    loading,
    ui,
    oncreate,
    onedit,
    onstrategyChange,
    ondelete,
    ondeleteSelected,
    highlightedId = null
  }: Props = $props();

  let searchQuery = $state('');
  let selectedIds: string[] = $state([]);

  let listLocked = $derived(isComboListLocked(ui));
  let bulkDeleting = $derived(isPending(ui, BULK_COMBOS_KEY));

  let filteredCombos = $derived(filterCombos(combos, searchQuery));
  let visibleSelectedIds = $derived(
    selectedIds.filter((id) => filteredCombos.some((c) => c.id === id))
  );
  let allSelected = $derived(
    filteredCombos.length > 0 && visibleSelectedIds.length === filteredCombos.length
  );

  function toggleSelectAll(checked: boolean) {
    selectedIds = checked ? filteredCombos.map((c) => c.id) : [];
  }

  function toggleSelectOne(id: string, checked: boolean) {
    selectedIds = checked
      ? (selectedIds.includes(id) ? selectedIds : [...selectedIds, id])
      : selectedIds.filter((item) => item !== id);
  }

  function handleDeleteSelected() {
    const idsToDelete = [...visibleSelectedIds];
    selectedIds = [];
    ondeleteSelected(idsToDelete);
  }
</script>

<div class="combos-header-bar" role="tabpanel" aria-label="Combos">
  <div class="combos-strategy-guide">
    <p>Group models under one name, then pick a strategy per combo:</p>
    <ul>
      <li><strong>Fallback</strong> — tries models in order (next on failure)</li>
      <li><strong>Round Robin</strong> — rotates models across requests to spread load</li>
    </ul>
  </div>

  <div class="combos-toolbar">
    <SearchInput
      bind:value={searchQuery}
      placeholder="Search combos..."
      ariaLabel="Search combos"
    />
    <Button size="sm" icon={Plus} disabled={bulkDeleting} onclick={oncreate}>
      Create Combo
    </Button>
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
      <Button size="sm" icon={Plus} onclick={oncreate}>Create Combo</Button>
    {/if}
  </section>
{:else}
  <div class="combos-list-wrap">
    <BulkSelectBar
      selectedCount={visibleSelectedIds.length}
      {allSelected}
      label={`Select all (${filteredCombos.length})`}
      busy={listLocked}
      deleting={bulkDeleting}
      ontoggleAll={toggleSelectAll}
      ondeleteSelected={handleDeleteSelected}
    />

    <div class="combos-list">
      {#each filteredCombos as combo (combo.id)}
        <ComboRow
          {combo}
          {knownModels}
          highlighted={highlightedId === combo.id}
          selected={visibleSelectedIds.includes(combo.id)}
          busy={isComboRowLocked(ui, combo.id)}
          deleting={isPending(ui, comboDeleteKey(combo.id))}
          ontoggleSelect={toggleSelectOne}
          {onstrategyChange}
          {onedit}
          {ondelete}
        />
      {/each}
    </div>
  </div>
{/if}
