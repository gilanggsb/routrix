<script lang="ts">
  import type { ProviderCardItem } from '../logic/providers-pure';
  import PillToggle from '../../dashboard/components/PillToggle.svelte';
  import ProviderIcon from './ProviderIcon.svelte';

  interface Props {
    card: ProviderCardItem;
    busy?: boolean;
    onopen: (id: string) => void;
    ontoggleProvider: (card: ProviderCardItem, nextActive: boolean) => void;
  }

  let { card, busy = false, onopen, ontoggleProvider }: Props = $props();

  function handleNavigate(event: MouseEvent) {
    event.preventDefault();
    onopen(card.id);
  }
</script>

<a
  href={`/dashboard/providers?provider=${encodeURIComponent(card.id)}`}
  class="provider-card rx-card"
  class:is-disabled={card.stats.allDisabled}
  onclick={handleNavigate}
  data-provider-card={card.id}
>
  <div class="provider-card-main">
    <div class="provider-card-identity">
      <ProviderIcon
        providerId={card.iconId}
        alt={card.name}
        shortCode={card.shortCode}
        color={card.color}
        custom={card.kind === 'custom'}
      />
      <div class="provider-card-meta">
        <h3>{card.name}</h3>
        <div class="provider-card-status">
          {#if card.stats.allDisabled}
            <span class="rx-badge off">Disabled</span>
          {:else if card.stats.connectedCount > 0}
            <span class="rx-badge ok">{card.stats.connectedCount} Connected</span>
          {:else}
            <span class="rx-muted">No connections</span>
          {/if}
          <span class="rx-badge">{card.badgeLabel}</span>
        </div>
      </div>
    </div>

    {#if card.stats.totalCount > 0}
      <div class="provider-card-toggle">
        <PillToggle
          checked={!card.stats.allDisabled}
          disabled={busy}
          label={card.stats.allDisabled ? `Enable ${card.name}` : `Disable ${card.name}`}
          ontoggle={(next) => ontoggleProvider(card, next)}
        />
      </div>
    {/if}
  </div>
</a>
