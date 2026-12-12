<script lang="ts">
  import { Plus, Puzzle, Server } from '@lucide/svelte';
  import SearchInput from '../../dashboard/components/SearchInput.svelte';
  import {
    filterProviderCards,
    type ProviderCardItem,
    type ProviderCatalog,
    type ProviderStatusFilter
  } from '../logic/providers';
  import ProviderCard from './ProviderCard.svelte';
  import SsrfTargetValidator from './SsrfTargetValidator.svelte';

  interface Props {
    catalog: ProviderCatalog;
    loading: boolean;
    busy: boolean;
    onopenProvider: (id: string) => void;
    onaddConnection: () => void;
    onaddNode: (nodeType: 'openai-compatible' | 'anthropic-compatible') => void;
    ontoggleProvider: (card: ProviderCardItem, nextActive: boolean) => void;
  }

  let {
    catalog,
    loading,
    busy,
    onopenProvider,
    onaddConnection,
    onaddNode,
    ontoggleProvider
  }: Props = $props();

  let searchQuery = $state('');
  let statusFilter: ProviderStatusFilter = $state('all');

  let filteredCustomCards = $derived(
    filterProviderCards(catalog.customCards, searchQuery, statusFilter)
  );
  let filteredBuiltinCards = $derived(
    filterProviderCards(catalog.builtinCards, searchQuery, statusFilter)
  );
</script>

<SsrfTargetValidator {busy} />

<div class="providers-toolbar">
  <SearchInput
    bind:value={searchQuery}
    placeholder="Search providers..."
    ariaLabel="Search providers"
    className="providers-search-box"
  />

  <div class="toolbar-actions">
    <select
      class="toolbar-select"
      bind:value={statusFilter}
      aria-label="Filter providers by connection status"
    >
      <option value="all">All Status</option>
      <option value="connected">Connected</option>
      <option value="disabled">Disabled</option>
      <option value="empty">No connections</option>
    </select>

    <button
      type="button"
      class="rx-btn small"
      disabled={busy}
      onclick={onaddConnection}
    >
      <Plus size={15} />
      <span>Add Connection</span>
    </button>
  </div>
</div>

{#if loading}
  <section class="rx-card">
    <p class="rx-muted">Loading providers and nodes…</p>
  </section>
{:else}
  <section class="provider-section" aria-labelledby="custom-providers-heading">
    <div class="section-header">
      <h2 id="custom-providers-heading">Custom Providers (Compatible Nodes)</h2>
      <div class="section-actions">
        <button
          type="button"
          class="rx-btn small"
          disabled={busy}
          onclick={() => onaddNode('anthropic-compatible')}
        >
          <Plus size={15} />
          <span>Add Anthropic Compatible</span>
        </button>
        <button
          type="button"
          class="rx-btn secondary small"
          disabled={busy}
          onclick={() => onaddNode('openai-compatible')}
        >
          <Plus size={15} />
          <span>Add OpenAI Compatible</span>
        </button>
      </div>
    </div>

    {#if catalog.customCards.length === 0}
      <div class="empty-dashed-box">
        <Puzzle size={18} />
        <span>No custom provider nodes — use buttons above to add OpenAI/Anthropic compatible endpoints</span>
      </div>
    {:else if filteredCustomCards.length === 0}
      <div class="empty-dashed-box">
        <span class="rx-muted">No custom providers match your search or status filter.</span>
      </div>
    {:else}
      <div class="providers-grid">
        {#each filteredCustomCards as card (card.id)}
          <ProviderCard
            {card}
            {busy}
            onopen={onopenProvider}
            {ontoggleProvider}
          />
        {/each}
      </div>
    {/if}
  </section>

  <section class="provider-section" aria-labelledby="core-providers-heading">
    <div class="section-header">
      <div class="card-header-title">
        <Server size={17} class="card-header-icon" />
        <h2 id="core-providers-heading">Core Providers</h2>
      </div>
    </div>

    {#if filteredBuiltinCards.length === 0}
      <div class="empty-dashed-box">
        <span class="rx-muted">No core providers match your search or status filter.</span>
      </div>
    {:else}
      <div class="providers-grid">
        {#each filteredBuiltinCards as card (card.id)}
          <ProviderCard
            {card}
            {busy}
            onopen={onopenProvider}
            {ontoggleProvider}
          />
        {/each}
      </div>
    {/if}
  </section>
{/if}
