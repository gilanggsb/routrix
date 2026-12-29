<script lang="ts">
  import { Lock } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import {
    PRIVACY_CATEGORY_META,
    type PrivacyAction,
    type PrivacyCategories,
    type PrivacyCategory
  } from '../../settings/logic/privacy-types';
  import { isNerCategory } from '../logic/privacy-summary';
  import ActionSegments from './ActionSegments.svelte';

  interface Props {
    categories: PrivacyCategories;
    saved: PrivacyCategories;
    /** Show the person and address rows. */
    nerOn: boolean;
    /** Rules with their own action, per type. */
    ruleDiff: Record<string, number>;
    onchange: (category: PrivacyCategory, action: PrivacyAction) => void;
    /** Open Rules with Changed only on and this type filtered. */
    onseerules: (category: PrivacyCategory) => void;
  }

  let { categories, saved, nerOn, ruleDiff, onchange, onseerules }: Props = $props();

  let rows = $derived(PRIVACY_CATEGORY_META.filter((meta) => nerOn || !isNerCategory(meta.id)));
</script>

<div class="clist" data-testid="privacy-category-list">
  {#each rows as meta (meta.id)}
    {@const diff = ruleDiff[meta.id] ?? 0}
    <div class="crow" data-testid={`privacy-cat-${meta.id}`}>
      <div class="lab">
        <span class="name">
          <b id={`privacy-cat-label-${meta.id}`}>{meta.label}</b>
          {#if categories[meta.id] !== saved[meta.id]}
            <span class="changed">(changed)</span>
          {/if}
        </span>
        <span class="desc">
          {meta.description}
          {#if diff > 0}
            <Button unstyled class="rx-badge rules-differ" onclick={() => onseerules(meta.id)}>
              {diff} {diff === 1 ? 'rule differs' : 'rules differ'}
            </Button>
          {/if}
        </span>
      </div>
      <ActionSegments
        value={categories[meta.id]}
        labelId={`privacy-cat-label-${meta.id}`}
        onchange={(action) => onchange(meta.id, action)}
      />
    </div>
  {/each}
  <div class="crow muted" data-testid="privacy-locked-credentials">
    <div class="lab">
      <b>Routrix credentials</b>
      <span class="desc">
        Your own gateway keys and session tokens. They cannot be changed or turned off.
      </span>
    </div>
    <span class="locked"><Lock size={14} aria-hidden="true" /> Always blocked</span>
  </div>
</div>

<style>
  .clist {
    display: grid;
    max-width: 46rem;
  }

  .crow {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 0.5rem 1rem;
    align-items: center;
    padding: 0.6rem 0;
    border-top: 1px solid rgba(41, 65, 95, 0.55);
  }

  .crow:first-child {
    border-top: 0;
  }

  .lab {
    display: grid;
    gap: 0.05rem;
    min-width: 0;
  }

  .lab b {
    color: var(--rx-text);
    font-size: 0.9rem;
  }

  .muted .lab b {
    color: var(--rx-text-muted);
  }

  .name {
    display: flex;
    gap: 0.35rem;
    align-items: baseline;
  }

  .changed {
    color: var(--rx-warning);
    font-size: 0.75rem;
  }

  .desc {
    color: var(--rx-text-muted);
    font-size: 0.78rem;
  }

  .lab :global(.rules-differ) {
    min-height: 44px;
    border: 0;
    background: var(--rx-warning-bg);
    color: var(--rx-warning);
    font: inherit;
    cursor: pointer;
  }

  .locked {
    display: inline-flex;
    gap: 0.35rem;
    align-items: center;
    justify-self: end;
    color: var(--rx-text-soft);
    font-size: 0.85rem;
    font-weight: 700;
  }

  @media (max-width: 560px) {
    .crow {
      grid-template-columns: 1fr;
    }

    .locked {
      justify-self: start;
    }
  }
</style>
