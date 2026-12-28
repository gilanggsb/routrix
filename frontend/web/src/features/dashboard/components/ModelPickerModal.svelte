<script lang="ts">
  import Button from './Button.svelte';
  import { Cpu, Info, Layers, Plus } from '@lucide/svelte';
  import ModalDialog from './ModalDialog.svelte';
  import SearchInput from './SearchInput.svelte';
  import {
    filterModelPickerGroups,
    type ModelPickerGroup
  } from '../logic/model-picker';

  interface Props {
    open: boolean;
    title: string;
    groups: ReadonlyArray<ModelPickerGroup>;
    selectedEntries: ReadonlyArray<string>;
    loadingCatalog: boolean;
    busy?: boolean;
    singleSelect?: boolean;
    customPatternPlaceholder?: string;
    ontoggleEntry: (entry: string) => void;
    onselectBatch: (entries: string[]) => void;
    ondeselectBatch: (entries: string[]) => void;
    onclose: () => void;
  }

  let {
    open,
    title,
    groups,
    selectedEntries,
    loadingCatalog,
    busy = false,
    singleSelect = false,
    customPatternPlaceholder = 'Add custom model or pattern (e.g. openai/gpt-4o)',
    ontoggleEntry,
    onselectBatch,
    ondeselectBatch,
    onclose
  }: Props = $props();

  let searchQuery = $state('');
  let customPattern = $state('');

  $effect(() => {
    if (open) {
      searchQuery = '';
      customPattern = '';
    }
  });

  let selectedLowerSet = $derived(new Set(selectedEntries.map((e) => e.toLowerCase())));
  let filtered = $derived(filterModelPickerGroups(groups, searchQuery));
  let allVisibleSelected = $derived(
    filtered.visibleItems.length > 0 &&
      filtered.visibleItems.every((item) => selectedLowerSet.has(item.toLowerCase()))
  );

  function handleSelectToggleAll() {
    if (filtered.visibleItems.length === 0) return;
    if (allVisibleSelected) {
      ondeselectBatch(filtered.visibleItems);
    } else {
      onselectBatch(filtered.visibleItems);
    }
  }

  function handlePickEntry(entry: string) {
    ontoggleEntry(entry);
    if (singleSelect) onclose();
  }

  function handleAddCustomPattern(event: SubmitEvent) {
    event.preventDefault();
    const pattern = customPattern.trim();
    if (!pattern || busy) return;
    if (singleSelect || !selectedLowerSet.has(pattern.toLowerCase())) {
      ontoggleEntry(pattern);
    }
    customPattern = '';
    if (singleSelect) onclose();
  }
</script>

<ModalDialog {open} {title} size="lg" {onclose}>
  <div class="rx-model-picker">
    <div class="rx-picker-info-banner">
      <Info size={16} />
      <span>
        Click to add, click again to remove. Search supports exclusions (e.g.
        <code>claude -haiku</code>) and RegEx (<code>/pattern/</code>).
      </span>
    </div>

    <SearchInput
      id="key-access-search"
      bind:value={searchQuery}
      placeholder="Search models (e.g. claude -haiku, !embed, /regex/)..."
      ariaLabel="Search combos and models"
    />

    <div class="rx-picker-toolbar">
      <span class="rx-muted">{filtered.visibleItems.length} models</span>
      {#if !singleSelect && filtered.visibleItems.length > 0}
        <Button
          type="button"
          variant="secondary" size="sm"
          disabled={busy}
          onclick={handleSelectToggleAll}
        >
          {allVisibleSelected
            ? `Deselect All (${filtered.visibleItems.length})`
            : `Select All (${filtered.visibleItems.length})`}
        </Button>
      {/if}
    </div>

    {#if loadingCatalog}
      <p class="rx-muted">Loading combos and models…</p>
    {:else if filtered.groups.length === 0}
      <p class="rx-muted">No combos or models match your search.</p>
    {:else}
      <div class="rx-picker-groups-scroll">
        {#each filtered.groups as group (group.id)}
          <div class="rx-picker-group">
            <div class="rx-picker-group-header">
              {#if group.kind === 'combos'}
                <Layers size={15} />
              {:else}
                <Cpu size={15} />
              {/if}
              <span>{group.label}</span>
              <span class="rx-picker-group-count">({group.items.length})</span>
            </div>

            <div class="rx-picker-chips">
              {#each group.items as item (item)}
                {@const isSelected = selectedLowerSet.has(item.toLowerCase())}
                <Button
                  unstyled
                  type="button"
                  class={`rx-picker-chip${isSelected ? ' selected' : ''}`}
                  disabled={busy}
                  aria-pressed={isSelected}
                  onclick={() => handlePickEntry(item)}
                >
                  {item}
                </Button>
              {/each}
            </div>
          </div>
        {/each}
      </div>
    {/if}

    <form class="rx-picker-custom-form" onsubmit={handleAddCustomPattern}>
      <input
        id="key-custom-pattern"
        type="text"
        bind:value={customPattern}
        placeholder={customPatternPlaceholder}
        aria-label="Custom model or pattern"
      />
      <Button type="submit" variant="secondary" size="sm" disabled={!customPattern.trim() || busy}>
        <Plus size={14} />
        <span>Add pattern</span>
      </Button>
    </form>
  </div>
</ModalDialog>
