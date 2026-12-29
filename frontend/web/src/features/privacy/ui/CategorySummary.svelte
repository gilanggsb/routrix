<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import type { PrivacyCategories } from '../../settings/logic/privacy-types';
  import { ACTION_LABELS, ACTION_ORDER, groupByAction } from '../logic/privacy-summary';

  interface Props {
    categories: PrivacyCategories;
    nerOn: boolean;
    /** Rules with their own action or switched off. */
    ruleCount: number;
    changed: boolean;
    onseerules: () => void;
  }

  let { categories, nerOn, ruleCount, changed, onseerules }: Props = $props();

  let groups = $derived(groupByAction(categories, nerOn));
  const DOTS = {
    block: 'var(--rx-danger)',
    redact: 'var(--rx-accent)',
    log_only: 'var(--rx-success)'
  } as const;
</script>

<div class="sumlist" data-testid="privacy-summary">
  {#each ACTION_ORDER.filter((action) => groups[action].length > 0) as action (action)}
    <div class="sumline" data-testid={`summary-${action}`}>
      <span class="act">
        <i class="dot" style:background={DOTS[action]} aria-hidden="true"></i>
        {ACTION_LABELS[action]}
      </span>
      <span class="what">{groups[action].join(', ')}</span>
    </div>
  {/each}
</div>

{#if ruleCount > 0}
  <p class="rx-field-hint" data-testid="privacy-own-actions">
    {ruleCount}
    {ruleCount === 1 ? 'rule has its' : 'rules have their'} own action.
    <Button unstyled class="linkbtn" onclick={onseerules}>See in Rules</Button>
  </p>
{/if}

{#if changed}
  <p class="changed" role="status">Changed, not saved yet.</p>
{/if}

<style>
  .sumlist {
    display: grid;
    gap: 0.55rem;
    max-width: 46rem;
  }

  .sumline {
    display: grid;
    grid-template-columns: 6.5rem minmax(0, 1fr);
    gap: 0.6rem;
    align-items: baseline;
    font-size: 0.88rem;
  }

  .act {
    display: inline-flex;
    gap: 0.4rem;
    align-items: center;
    font-weight: 800;
    color: #fff;
  }

  .dot {
    display: inline-block;
    width: 0.55rem;
    height: 0.55rem;
    border-radius: 999px;
  }

  .what {
    color: var(--rx-text-soft);
    overflow-wrap: anywhere;
  }

  .changed {
    margin: 0;
    font-size: 0.82rem;
    color: var(--rx-warning);
  }

  p :global(.linkbtn) {
    min-height: 44px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--rx-accent);
    font: inherit;
    font-weight: 700;
    text-decoration: underline;
    text-underline-offset: 3px;
    cursor: pointer;
  }

  p :global(.linkbtn:focus-visible) {
    outline: 2px solid var(--rx-accent);
    outline-offset: 1px;
  }

  @media (max-width: 480px) {
    .sumline {
      grid-template-columns: 1fr;
      gap: 0.1rem;
    }
  }
</style>
