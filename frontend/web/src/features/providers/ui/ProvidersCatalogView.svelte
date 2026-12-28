<script lang="ts">
  import { ChevronDown, KeyRound, Plus, Puzzle, Sparkles } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import SearchInput from '../../dashboard/components/SearchInput.svelte';
  import type { ActionState } from '../../dashboard/logic/action-runner';
  import {
    filterProviderCards,
    isProviderBusy,
    type ProviderCardItem,
    type ProviderCatalog,
    type ProviderStatusFilter
  } from '../logic/providers';
  import ProviderCard from './ProviderCard.svelte';
  import SsrfTargetValidator from './SsrfTargetValidator.svelte';

  interface Props {
    catalog: ProviderCatalog;
    /** Shows the custom node section only. */
    nodesOnly?: boolean;
    loading: boolean;
    ui: ActionState;
    showAllApiKey?: boolean;
    onopenProvider: (id: string) => void;
    onaddConnection: () => void;
    onaddNode: (nodeType: 'openai-compatible' | 'anthropic-compatible') => void;
    ontoggleProvider: (card: ProviderCardItem, nextActive: boolean) => void;
    ontoggleShowAllApiKey?: () => void;
  }

  let {
    catalog,
    nodesOnly = false,
    loading,
    ui,
    showAllApiKey = false,
    onopenProvider,
    onaddConnection,
    onaddNode,
    ontoggleProvider,
    ontoggleShowAllApiKey
  }: Props = $props();

  const APIKEY_INITIAL_VISIBLE = 16;

  let searchQuery = $state('');
  let statusFilter: ProviderStatusFilter = $state('all');
  let localShowAllApiKey = $state(false);
  let effectiveShowAllApiKey = $derived(showAllApiKey || localShowAllApiKey);

  let isFiltering = $derived(searchQuery.trim().length > 0 || statusFilter !== 'all');
  // The Nodes tab has no search toolbar, so a hidden filter must not apply there.
  let filteredCustomCards = $derived(
    nodesOnly ? catalog.customCards : filterProviderCards(catalog.customCards, searchQuery, statusFilter)
  );
  let filteredFreeTierCards = $derived(
    filterProviderCards(catalog.freeTierCards, searchQuery, statusFilter)
  );
  let filteredApiKeyCards = $derived(
    filterProviderCards(catalog.apiKeyCards, searchQuery, statusFilter)
  );
  let visibleApiKeyCards = $derived(
    isFiltering || effectiveShowAllApiKey
      ? filteredApiKeyCards
      : filteredApiKeyCards.slice(0, APIKEY_INITIAL_VISIBLE)
  );
  let hiddenApiKeyCount = $derived(
    Math.max(0, filteredApiKeyCards.length - visibleApiKeyCards.length)
  );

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

{#if !nodesOnly}
  <SsrfTargetValidator />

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

      <Button size="sm" icon={Plus} onclick={onaddConnection}>Add Connection</Button>
    </div>
  </div>
{/if}

{#if loading}
  <section class="rx-card">
    <p class="rx-muted">Loading providers and nodes…</p>
  </section>
{:else}
  <section class="provider-section" aria-labelledby="custom-providers-heading">
    <div class="section-header">
      <h2 id="custom-providers-heading">Custom Providers (Compatible Nodes)</h2>
      <div class="section-actions">
        <Button size="sm" icon={Plus} onclick={() => onaddNode('anthropic-compatible')}>
          Add Anthropic Compatible
        </Button>
        <Button variant="secondary" size="sm" icon={Plus} onclick={() => onaddNode('openai-compatible')}>
          Add OpenAI Compatible
        </Button>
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
            busy={isProviderBusy(ui, card.id, card.connections)}
            onopen={onopenProvider}
            {ontoggleProvider}
          />
        {/each}
      </div>
    {/if}
  </section>

  {#if !nodesOnly}
    <section class="provider-section" aria-labelledby="free-tier-providers-heading">
      <div class="section-header">
        <div class="card-header-title">
          <Sparkles size={17} class="card-header-icon" />
          <h2 id="free-tier-providers-heading">Free Tier Providers</h2>
          <span class="rx-badge">{filteredFreeTierCards.length}</span>
        </div>
      </div>

      {#if filteredFreeTierCards.length === 0}
        <div class="empty-dashed-box">
          <span class="rx-muted">No free tier providers match your search or status filter.</span>
        </div>
      {:else}
        <div class="providers-grid">
          {#each filteredFreeTierCards as card (card.id)}
            <ProviderCard
              {card}
              busy={isProviderBusy(ui, card.id, card.connections)}
              onopen={onopenProvider}
              {ontoggleProvider}
            />
          {/each}
        </div>
      {/if}
    </section>

    <section class="provider-section" aria-labelledby="apikey-providers-heading">
      <div class="section-header">
        <div class="card-header-title">
          <KeyRound size={17} class="card-header-icon" />
          <h2 id="apikey-providers-heading">API Key Providers</h2>
          <span class="rx-badge">{filteredApiKeyCards.length}</span>
        </div>
      </div>

      {#if filteredApiKeyCards.length === 0}
        <div class="empty-dashed-box">
          <span class="rx-muted">No API key providers match your search or status filter.</span>
        </div>
      {:else}
        <div class="providers-grid">
          {#each visibleApiKeyCards as card (card.id)}
            <ProviderCard
              {card}
              busy={isProviderBusy(ui, card.id, card.connections)}
              onopen={onopenProvider}
              {ontoggleProvider}
            />
          {/each}
        </div>
        {#if hiddenApiKeyCount > 0}
          <Button
            variant="ghost"
            class="show-all-providers-btn"
            icon={ChevronDown}
            onclick={handleShowAllClick}
          >
            Show all {filteredApiKeyCards.length} API key providers
          </Button>
        {/if}
      {/if}
    </section>
  {/if}
{/if}
