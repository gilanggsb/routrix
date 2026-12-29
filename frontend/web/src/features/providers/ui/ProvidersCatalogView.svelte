<script lang="ts">
  import { ChevronDown, Plus } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import SearchInput from '../../dashboard/components/SearchInput.svelte';
  import {
    filterProviderCards,
    type ConnectionTestResults,
    type ProviderCardItem,
    type ProviderCatalog,
    type ProviderStatusFilter
  } from '../logic/providers';
  import ProviderCard from './ProviderCard.svelte';
  import ProviderIcon from './ProviderIcon.svelte';
  import SsrfTargetValidator from './SsrfTargetValidator.svelte';

  interface Props {
    catalog: ProviderCatalog;
    /** Shows the custom node section only. */
    nodesOnly?: boolean;
    loading: boolean;
    testResults: ConnectionTestResults;
    modelCount: (card: ProviderCardItem) => number;
    showAllApiKey?: boolean;
    onopenProvider: (id: string) => void;
    /** With a card, the drawer opens with that provider picked. */
    onaddConnection: (card?: ProviderCardItem) => void;
    onaddNode: (nodeType: 'openai-compatible' | 'anthropic-compatible') => void;
    ontoggleShowAllApiKey?: () => void;
  }

  let {
    catalog,
    nodesOnly = false,
    loading,
    testResults,
    modelCount,
    showAllApiKey = false,
    onopenProvider,
    onaddConnection,
    onaddNode,
    ontoggleShowAllApiKey
  }: Props = $props();

  const APIKEY_INITIAL_VISIBLE = 16;

  let searchQuery = $state('');
  let statusFilter: ProviderStatusFilter = $state('all');
  let localShowAllApiKey = $state(false);
  let effectiveShowAllApiKey = $derived(showAllApiKey || localShowAllApiKey);

  let isFiltering = $derived(searchQuery.trim().length > 0 || statusFilter !== 'all');
  // A custom node is configured even before it has a connection.
  let listCards = $derived(
    nodesOnly
      ? catalog.customCards
      : [
          ...[...catalog.freeTierCards, ...catalog.apiKeyCards].filter(
            (card) => card.stats.totalCount > 0
          ),
          ...catalog.customCards
        ]
  );
  // The Nodes tab has no search toolbar, so a hidden filter must not apply there.
  let filteredListCards = $derived(
    nodesOnly ? listCards : filterProviderCards(listCards, searchQuery, statusFilter)
  );
  let availableFreeCards = $derived(
    filterProviderCards(catalog.freeTierCards, searchQuery, statusFilter).filter(
      (card) => card.stats.totalCount === 0
    )
  );
  // The "Add OpenAI Compatible" tile already covers the generic built-in entry.
  let availableApiKeyCards = $derived(
    filterProviderCards(catalog.apiKeyCards, searchQuery, statusFilter).filter(
      (card) => card.stats.totalCount === 0 && card.id !== 'openai-compatible'
    )
  );
  let visibleApiKeyCards = $derived(
    isFiltering || effectiveShowAllApiKey
      ? availableApiKeyCards
      : availableApiKeyCards.slice(0, APIKEY_INITIAL_VISIBLE)
  );
  let hiddenApiKeyCount = $derived(availableApiKeyCards.length - visibleApiKeyCards.length);
  let availableCards = $derived([...availableFreeCards, ...visibleApiKeyCards]);

  function handleShowAllClick(event: MouseEvent) {
    event.preventDefault();
    event.stopPropagation();
    if (ontoggleShowAllApiKey) {
      ontoggleShowAllApiKey();
    } else {
      localShowAllApiKey = true;
    }
  }

</script>

{#snippet nodeTiles()}
  <Button
    unstyled
    class="provider-tile custom"
    onclick={() => onaddNode('openai-compatible')}
  >
    <Plus size={16} aria-hidden="true" />
    <span class="provider-tile-name">Add OpenAI Compatible</span>
  </Button>
  <Button
    unstyled
    class="provider-tile custom"
    onclick={() => onaddNode('anthropic-compatible')}
  >
    <Plus size={16} aria-hidden="true" />
    <span class="provider-tile-name">Add Anthropic Compatible</span>
  </Button>
{/snippet}

{#if !nodesOnly}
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

      <Button size="sm" icon={Plus} onclick={() => onaddConnection()}>Add Connection</Button>
    </div>
  </div>
{/if}

{#if loading}
  <section class="rx-card">
    <p class="rx-muted">Loading providers and nodes…</p>
  </section>
{:else}
  <section class="provider-section" aria-labelledby="provider-list-heading">
    <div class="section-header">
      <div class="card-header-title">
        <h2 id="provider-list-heading">
          {nodesOnly ? 'Custom Providers (Compatible Nodes)' : 'Connected'}
        </h2>
        <span class="rx-badge">{filteredListCards.length}</span>
      </div>
    </div>

    {#if filteredListCards.length === 0}
      <div class="empty-dashed-box">
        <span>
          {#if isFiltering && !nodesOnly && listCards.length > 0}
            No providers match your search or status filter.
          {:else if nodesOnly}
            No custom provider nodes yet.
          {:else}
            No providers connected yet. Pick one below.
          {/if}
        </span>
      </div>
    {:else}
      <div class="rx-card provider-list">
        <div class="provider-list-head" aria-hidden="true">
          <span></span>
          <span>Provider</span>
          <span>Connections</span>
          <span>Status</span>
          <span class="provider-row-models">Models</span>
          <span></span>
        </div>
        {#each filteredListCards as card (card.id)}
          <ProviderCard {card} modelCount={modelCount(card)} {testResults} onopen={onopenProvider} />
        {/each}
      </div>
    {/if}
  </section>

  <section class="provider-section" aria-labelledby="add-provider-heading">
    <div class="section-header">
      <h2 id="add-provider-heading">{nodesOnly ? 'Add a node' : 'Add a provider'}</h2>
    </div>

    <div class="provider-tiles">
      {#if !nodesOnly}
        {#each availableCards as card (card.id)}
          <Button
            unstyled
            class="provider-tile"
            data-provider-card={card.id}
            onclick={() => onaddConnection(card)}
          >
            <ProviderIcon
              providerId={card.iconId}
              alt=""
              shortCode={card.shortCode}
              color={card.color}
            />
            <span class="provider-tile-name" title={card.name}>{card.name}</span>
            {#if card.category === 'free-tier'}<small>free tier</small>{/if}
          </Button>
        {/each}
      {/if}
      {@render nodeTiles()}
    </div>

    {#if !nodesOnly && hiddenApiKeyCount > 0}
      <Button
        variant="ghost"
        class="show-all-providers-btn"
        icon={ChevronDown}
        onclick={handleShowAllClick}
      >
        Show all {availableApiKeyCards.length} API key providers
      </Button>
    {/if}
  </section>

  {#if !nodesOnly}
    <SsrfTargetValidator />
  {/if}
{/if}
