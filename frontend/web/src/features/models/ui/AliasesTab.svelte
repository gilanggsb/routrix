<script lang="ts">
  import { Plus, Tag } from '@lucide/svelte';
  import BulkSelectBar from '../../dashboard/components/BulkSelectBar.svelte';
  import SearchInput from '../../dashboard/components/SearchInput.svelte';
  import { filterAliases, type AliasEntry } from '../logic/models-pure';
  import AliasRow from './AliasRow.svelte';

  interface Props {
    entries: ReadonlyArray<AliasEntry>;
    loading: boolean;
    busy: boolean;
    oncreate: () => void;
    onedit: (entry: AliasEntry) => void;
    ondelete: (alias: string) => void;
    ondeleteSelected: (aliases: string[]) => void;
    highlightedAlias?: string | null;
  }

  let {
    entries,
    loading,
    busy,
    oncreate,
    onedit,
    ondelete,
    ondeleteSelected,
    highlightedAlias = null
  }: Props = $props();

  let searchQuery = $state('');
  let selectedNames: string[] = $state([]);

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
    <button
      type="button"
      class="rx-btn small"
      disabled={busy}
      onclick={oncreate}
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
      {entries.length === 0 ? 'No model aliases yet' : 'No aliases match your search'}
    </p>
    <p class="rx-muted">
      {entries.length === 0
        ? 'Create a shortcut alias so clients can use short model names for any provider model or combo.'
        : 'Try clearing or adjusting your search query.'}
    </p>
    {#if entries.length === 0}
      <button type="button" class="rx-btn small" onclick={oncreate}>
        <Plus size={15} />
        <span>Create Alias</span>
      </button>
    {/if}
  </section>
{:else}
  <div class="combos-list-wrap">
    <BulkSelectBar
      selectedCount={visibleSelectedNames.length}
      {allSelected}
      label={`Select all (${filteredAliases.length})`}
      {busy}
      ontoggleAll={toggleSelectAll}
      ondeleteSelected={handleDeleteSelected}
    />

    <div class="combos-list">
      {#each filteredAliases as entry (entry.alias)}
        <AliasRow
          {entry}
          highlighted={highlightedAlias === entry.alias}
          selected={visibleSelectedNames.includes(entry.alias)}
          {busy}
          ontoggleSelect={toggleSelectOne}
          {onedit}
          {ondelete}
        />
      {/each}
    </div>
  </div>
{/if}
