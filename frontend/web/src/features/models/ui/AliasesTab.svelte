<script lang="ts">
  import { Plus, Tag } from '@lucide/svelte';
  import type { ActionState } from '../../dashboard/logic/action-runner';
  import { isPending } from '../../dashboard/logic/action-runner';
  import BulkSelectBar from '../../dashboard/components/BulkSelectBar.svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import SearchInput from '../../dashboard/components/SearchInput.svelte';
  import {
    BULK_ALIASES_KEY,
    filterAliases,
    isAliasListLocked,
    isAliasRowLocked,
    aliasDeleteKey,
    type AliasEntry
  } from '../logic/models';
  import AliasRow from './AliasRow.svelte';

  interface Props {
    entries: ReadonlyArray<AliasEntry>;
    knownModels?: ReadonlySet<string>;
    loading: boolean;
    ui: ActionState;
    oncreate: () => void;
    onedit: (entry: AliasEntry) => void;
    ondelete: (alias: string) => void;
    ondeleteSelected: (aliases: string[]) => void;
    highlightedAlias?: string | null;
  }

  let {
    entries,
    knownModels = new Set<string>(),
    loading,
    ui,
    oncreate,
    onedit,
    ondelete,
    ondeleteSelected,
    highlightedAlias = null
  }: Props = $props();

  let searchQuery = $state('');
  let selectedNames: string[] = $state([]);

  let listLocked = $derived(isAliasListLocked(ui));
  let bulkDeleting = $derived(isPending(ui, BULK_ALIASES_KEY));

  let filteredAliases = $derived(filterAliases(entries, searchQuery));
  let visibleSelectedNames = $derived(
    selectedNames.filter((name) => filteredAliases.some((a) => a.alias === name))
  );
  let allSelected = $derived(
    filteredAliases.length > 0 && visibleSelectedNames.length === filteredAliases.length
  );

  function toggleSelectAll(checked: boolean) {
    selectedNames = checked ? filteredAliases.map((a) => a.alias) : [];
  }

  function toggleSelectOne(alias: string, checked: boolean) {
    selectedNames = checked
      ? (selectedNames.includes(alias) ? selectedNames : [...selectedNames, alias])
      : selectedNames.filter((item) => item !== alias);
  }

  function handleDeleteSelected() {
    const namesToDelete = [...visibleSelectedNames];
    selectedNames = [];
    ondeleteSelected(namesToDelete);
  }
</script>

<div class="combos-header-bar" role="tabpanel" aria-label="Model Alias">
  <div class="combos-strategy-guide">
    <p>Map a short alias name to any combo or provider model:</p>
    <ul>
      <li><strong>Example</strong> — calling <code>gpt-5-luna</code> routes to <code>weize/wz/gpt-6-luna</code></li>
      <li><strong>Chaining</strong> — aliases resolve up to 5 hops before combo expansion</li>
    </ul>
  </div>

  <div class="combos-toolbar">
    <SearchInput
      bind:value={searchQuery}
      placeholder="Search aliases..."
      ariaLabel="Search aliases"
    />
    <Button size="sm" icon={Plus} disabled={bulkDeleting} onclick={oncreate}>
      Create Alias
    </Button>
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
      {entries.length === 0 ? 'No model aliases yet' : 'No aliases match your search'}
    </p>
    <p class="rx-muted">
      {entries.length === 0
        ? 'Create a shortcut alias so clients can use short model names for any provider model or combo.'
        : 'Try clearing or adjusting your search query.'}
    </p>
    {#if entries.length === 0}
      <Button size="sm" icon={Plus} onclick={oncreate}>Create Alias</Button>
    {/if}
  </section>
{:else}
  <div class="combos-list-wrap">
    <BulkSelectBar
      selectedCount={visibleSelectedNames.length}
      {allSelected}
      label={`Select all (${filteredAliases.length})`}
      busy={listLocked}
      deleting={bulkDeleting}
      ontoggleAll={toggleSelectAll}
      ondeleteSelected={handleDeleteSelected}
    />

    <div class="combos-list">
      {#each filteredAliases as entry (entry.alias)}
        <AliasRow
          {entry}
          {knownModels}
          highlighted={highlightedAlias === entry.alias}
          selected={visibleSelectedNames.includes(entry.alias)}
          busy={isAliasRowLocked(ui, entry.alias)}
          deleting={isPending(ui, aliasDeleteKey(entry.alias))}
          ontoggleSelect={toggleSelectOne}
          {onedit}
          {ondelete}
        />
      {/each}
    </div>
  </div>
{/if}
