<script lang="ts">
  import { ChevronRight, CircleAlert } from '@lucide/svelte';
  import {
    providerHealth,
    providerHostLabel,
    providerProblem,
    type ConnectionTestResults,
    type ProviderCardItem
  } from '../logic/providers-pure';
  import ProviderIcon from './ProviderIcon.svelte';

  interface Props {
    card: ProviderCardItem;
    modelCount: number;
    testResults: ConnectionTestResults;
    onopen: (id: string) => void;
  }

  let { card, modelCount, testResults, onopen }: Props = $props();

  let problem = $derived(providerProblem(card, testResults));

  function handleNavigate(event: MouseEvent) {
    event.preventDefault();
    onopen(card.id);
  }
</script>

<a
  href={`/dashboard/providers?provider=${encodeURIComponent(card.id)}`}
  class="provider-row"
  onclick={handleNavigate}
  data-provider-card={card.id}
>
  <ProviderIcon
    providerId={card.iconId}
    alt=""
    shortCode={card.shortCode}
    color={card.color}
    custom={card.kind === 'custom'}
  />
  <span class="provider-row-name">
    <strong title={card.name}>{card.name}</strong>
    <span class="provider-row-host rx-mono">{providerHostLabel(card)}</span>
  </span>
  <span class="provider-row-conns">
    {card.stats.totalCount} connection{card.stats.totalCount === 1 ? '' : 's'}
  </span>
  <span class="provider-row-status">
    {#if problem}
      <span class="rx-badge problem-badge {problem.tone}">
        <CircleAlert size={12} aria-hidden="true" />
        {problem.text}
      </span>
    {:else}
      <span class="provider-row-health">{providerHealth(card, testResults)}</span>
    {/if}
  </span>
  <span class="provider-row-models">{modelCount} model{modelCount === 1 ? '' : 's'}</span>
  <ChevronRight size={16} class="provider-row-chevron" aria-hidden="true" />
</a>
