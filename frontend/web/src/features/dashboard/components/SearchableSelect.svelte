<script lang="ts">
  import Button from './Button.svelte';
  import { tick } from 'svelte';
  import { Check, ChevronDown, Search } from '@lucide/svelte';

  export interface SearchableSelectOption {
    value: string;
    label: string;
    meta?: string;
  }

  interface Props {
    id: string;
    value: string;
    options: readonly SearchableSelectOption[];
    placeholder?: string;
    searchPlaceholder?: string;
    emptyMessage?: string;
    disabled?: boolean;
  }

  let {
    id,
    value = $bindable(''),
    options,
    placeholder = 'Select an option…',
    searchPlaceholder = 'Search…',
    emptyMessage = 'No matching options.',
    disabled = false
  }: Props = $props();

  let open = $state(false);
  let searchQuery = $state('');
  let containerEl: HTMLDivElement | undefined = $state();
  let searchEl: HTMLInputElement | undefined = $state();

  let selectedOption = $derived(options.find((opt) => opt.value === value) ?? null);

  let filteredOptions = $derived.by(() => {
    const needle = searchQuery.trim().toLowerCase();
    if (!needle) return [...options];
    return options.filter(
      (opt) =>
        opt.label.toLowerCase().includes(needle) ||
        opt.value.toLowerCase().includes(needle) ||
        (opt.meta?.toLowerCase().includes(needle) ?? false)
    );
  });

  async function toggleOpen() {
    if (disabled) return;
    if (open) {
      open = false;
      searchQuery = '';
      return;
    }
    searchQuery = '';
    open = true;
    await tick();
    searchEl?.focus();
  }

  function selectOption(nextValue: string) {
    value = nextValue;
    open = false;
    searchQuery = '';
  }

  function handleKeydown(event: KeyboardEvent) {
    if (event.key === 'Escape' && open) {
      event.preventDefault();
      open = false;
      searchQuery = '';
    }
  }

  function handleWindowPointerDown(event: PointerEvent) {
    if (!open || !containerEl) return;
    const target = event.target;
    if (target instanceof Node && !containerEl.contains(target)) {
      open = false;
      searchQuery = '';
    }
  }
</script>

<svelte:window onpointerdown={handleWindowPointerDown} />

<div class="searchable-select" class:is-open={open} bind:this={containerEl}>
  <Button
    unstyled
    {id}
    type="button"
    role="combobox"
    aria-expanded={open}
    aria-haspopup="listbox"
    aria-controls={`${id}-listbox`}
    class="searchable-select-trigger"
    {disabled}
    onclick={() => void toggleOpen()}
    onkeydown={handleKeydown}
  >
    <span class="trigger-text" class:is-placeholder={!selectedOption}>
      {selectedOption ? selectedOption.label : placeholder}
    </span>
    <span class="trigger-right">
      {#if selectedOption?.meta}
        <span class="trigger-meta">{selectedOption.meta}</span>
      {/if}
      <ChevronDown size={15} class="trigger-chevron" />
    </span>
  </Button>

  {#if open}
    <div id={`${id}-listbox`} class="searchable-select-menu" role="listbox">
      <div class="searchable-select-search">
        <Search size={14} class="search-icon" />
        <input
          id={`${id}-search`}
          bind:this={searchEl}
          type="search"
          bind:value={searchQuery}
          placeholder={searchPlaceholder}
          autocomplete="off"
          onkeydown={handleKeydown}
        />
      </div>

      <div class="searchable-select-list">
        {#if filteredOptions.length === 0}
          <div class="searchable-select-empty">{emptyMessage}</div>
        {:else}
          {#each filteredOptions as option (option.value)}
            {@const selected = option.value === value}
            <Button
              unstyled
              type="button"
              role="option"
              aria-selected={selected}
              class={`searchable-select-option${selected ? ' is-selected' : ''}`}
              onclick={() => selectOption(option.value)}
            >
              <span class="option-main">
                {#if selected}
                  <Check size={14} class="option-check" />
                {/if}
                <span class="option-label">{option.label}</span>
              </span>
              {#if option.meta}
                <span class="option-category">{option.meta}</span>
              {/if}
            </Button>
          {/each}
        {/if}
      </div>
    </div>
  {/if}
</div>
