<script lang="ts">
  import { Cpu, Info, Layers, Plus, Search } from '@lucide/svelte';
  import type { ApiKeyMeta } from '../../../lib/api-client';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import {
    filterKeyAccessGroups,
    parseAllowList,
    type KeyAccessGroup
  } from '../logic/keys-pure';

  interface Props {
    apiKey: ApiKeyMeta | null;
    groups: ReadonlyArray<KeyAccessGroup>;
    loadingCatalog: boolean;
    busy: boolean;
    ontoggleEntry: (entry: string) => void;
    onselectBatch: (entries: string[]) => void;
    ondeselectBatch: (entries: string[]) => void;
    onclose: () => void;
  }

  let {
    apiKey,
    groups,
    loadingCatalog,
    busy,
    ontoggleEntry,
    onselectBatch,
    ondeselectBatch,
    onclose
  }: Props = $props();

  let searchQuery = $state('');
  let customPattern = $state('');

  $effect(() => {
    if (apiKey) {
      searchQuery = '';
      customPattern = '';
    }
  });

  let allowEntries = $derived(apiKey ? parseAllowList(apiKey.accessAllow) : []);
  let allowLowerSet = $derived(new Set(allowEntries.map((e) => e.toLowerCase())));
  let filtered = $derived(filterKeyAccessGroups(groups, searchQuery));
  let allVisibleSelected = $derived(
    filtered.visibleItems.length > 0 &&
      filtered.visibleItems.every((item) => allowLowerSet.has(item.toLowerCase()))
  );

  function handleSelectToggleAll() {
    if (filtered.visibleItems.length === 0) return;
    if (allVisibleSelected) {
      ondeselectBatch(filtered.visibleItems);
    } else {
      onselectBatch(filtered.visibleItems);
    }
  }

  function handleAddCustomPattern(event: SubmitEvent) {
    event.preventDefault();
    const pattern = customPattern.trim();
    if (!pattern || busy) return;
    if (!allowLowerSet.has(pattern.toLowerCase())) {
      ontoggleEntry(pattern);
    }
    customPattern = '';
  }
</script>

<ModalDialog
  open={apiKey !== null}
  title={apiKey ? `Allowed for "${apiKey.name}"` : 'Allowed models'}
  size="lg"
  {onclose}
>
  <div class="key-access-modal">
    <div class="access-info-banner">
      <Info size={16} />
      <span>
        Click to add, click again to remove. Search supports exclusions (e.g.
        <code>claude -haiku</code>) and RegEx (<code>/pattern/</code>).
      </span>
    </div>

    <div class="access-search-wrap">
      <Search size={15} class="access-search-icon" />
      <input
        id="key-access-search"
        type="search"
        class="access-search-input"
        bind:value={searchQuery}
        placeholder="Search models (e.g. claude -haiku, !embed, /regex/)..."
        aria-label="Search combos and models"
      />
    </div>

    <div class="access-toolbar">
      <span class="rx-muted">{filtered.visibleItems.length} models</span>
      {#if filtered.visibleItems.length > 0}
        <button
          type="button"
          class="rx-btn secondary small"
          disabled={busy}
          onclick={handleSelectToggleAll}
        >
          {allVisibleSelected
            ? `Deselect All (${filtered.visibleItems.length})`
            : `Select All (${filtered.visibleItems.length})`}
        </button>
      {/if}
    </div>

    {#if loadingCatalog}
      <p class="rx-muted">Loading combos and models…</p>
    {:else if filtered.groups.length === 0}
      <p class="rx-muted">No combos or models match your search.</p>
    {:else}
      <div class="access-groups-scroll">
        {#each filtered.groups as group (group.id)}
          <div class="access-group">
            <div class="access-group-header">
              {#if group.kind === 'combos'}
                <Layers size={15} />
              {:else}
                <Cpu size={15} />
              {/if}
              <span>{group.label}</span>
              <span class="access-group-count">({group.items.length})</span>
            </div>

            <div class="access-chips">
              {#each group.items as item (item)}
                {@const isSelected = allowLowerSet.has(item.toLowerCase())}
                <button
                  type="button"
                  class="access-chip"
                  class:selected={isSelected}
                  disabled={busy}
                  aria-pressed={isSelected}
                  onclick={() => ontoggleEntry(item)}
                >
                  {item}
                </button>
              {/each}
            </div>
          </div>
        {/each}
      </div>
    {/if}

    <form class="access-custom-form" onsubmit={handleAddCustomPattern}>
      <input
        id="key-custom-pattern"
        type="text"
        bind:value={customPattern}
        placeholder="Add wildcard or custom pattern (e.g. openai/*)"
        aria-label="Custom allowed model pattern"
      />
      <button type="submit" class="rx-btn secondary small" disabled={!customPattern.trim() || busy}>
        <Plus size={14} />
        <span>Add pattern</span>
      </button>
    </form>
  </div>
</ModalDialog>
