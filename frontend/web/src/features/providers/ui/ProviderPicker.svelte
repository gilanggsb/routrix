<script lang="ts">
  import { Plus } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import SearchInput from '../../dashboard/components/SearchInput.svelte';
  import { filterProviderCards, type ProviderCardItem } from '../logic/providers';
  import ProviderIcon from './ProviderIcon.svelte';

  interface Props {
    cards: ProviderCardItem[];
    onpick: (card: ProviderCardItem) => void;
    onaddNode: (nodeType: 'openai-compatible' | 'anthropic-compatible') => void;
  }

  let { cards, onpick, onaddNode }: Props = $props();

  let query = $state('');
  // The "Not in the list?" tile already covers the generic OpenAI compatible entry.
  let pickable = $derived(cards.filter((card) => card.id !== 'openai-compatible'));
  let matches = $derived(filterProviderCards(pickable, query, 'all'));

  function note(card: ProviderCardItem): string {
    if (card.stats.totalCount > 0) return `${card.stats.totalCount} connected`;
    return card.category === 'free-tier' ? 'Free tier' : '';
  }
</script>

<div class="picker">
  <SearchInput
    bind:value={query}
    placeholder={`Search ${pickable.length} providers`}
    ariaLabel="Search providers to add"
  />

  <div class="picker-tiles">
    {#each matches as card (card.id)}
      <Button
        unstyled
        class="provider-tile"
        data-provider-pick={card.id}
        onclick={() => onpick(card)}
      >
        <ProviderIcon
          providerId={card.iconId}
          alt=""
          shortCode={card.shortCode}
          color={card.color}
          custom={card.kind === 'custom'}
        />
        <span class="provider-tile-name" title={card.name}>{card.name}</span>
        {#if note(card)}<small>{note(card)}</small>{/if}
      </Button>
    {:else}
      <p class="rx-muted">No providers match your search.</p>
    {/each}
  </div>

  <p class="form-group-title">Not in the list?</p>
  <div class="picker-tiles">
    <Button unstyled class="provider-tile custom" onclick={() => onaddNode('openai-compatible')}>
      <Plus size={16} aria-hidden="true" />
      <span class="provider-tile-name">OpenAI compatible</span>
    </Button>
    <Button unstyled class="provider-tile custom" onclick={() => onaddNode('anthropic-compatible')}>
      <Plus size={16} aria-hidden="true" />
      <span class="provider-tile-name">Anthropic compatible</span>
    </Button>
  </div>
</div>
