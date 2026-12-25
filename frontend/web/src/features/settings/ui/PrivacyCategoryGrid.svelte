<script lang="ts">
  import { Lock } from '@lucide/svelte';
  import {
    PRIVACY_CATEGORY_META,
    type PrivacyCategories,
    type PrivacyCategory
  } from '../logic/privacy-pure';
  import PrivacySection from './PrivacySection.svelte';

  interface Props {
    categories: PrivacyCategories;
    busy: boolean;
    onchange: (category: PrivacyCategory, value: string) => void;
  }

  let { categories, busy, onchange }: Props = $props();
</script>

<PrivacySection id="privacy-categories-heading" title="Category actions">
  <div class="privacy-locked" data-testid="privacy-locked-credentials">
    <div class="privacy-locked-row">
      <span class="privacy-locked-label">
        <Lock size={14} />
        Routrix credentials
      </span>
      <span class="rx-badge off">Block (locked)</span>
    </div>
    <span class="rx-field-hint">
      Routrix API keys and session tokens are always blocked. This cannot be changed or disabled.
    </span>
  </div>

  <fieldset class="privacy-categories" disabled={busy}>
    <legend class="privacy-legend">Other categories</legend>
    <div class="privacy-category-grid">
      {#each PRIVACY_CATEGORY_META as item}
        <div class="rx-field privacy-category-item">
          <label for={`privacy-cat-${item.id}`}>{item.label}</label>
          <select
            id={`privacy-cat-${item.id}`}
            value={categories[item.id]}
            onchange={(e) => onchange(item.id, (e.currentTarget as HTMLSelectElement).value)}
          >
            <option value="log_only">Log only</option>
            <option value="redact">Redact</option>
            <option value="block">Block</option>
          </select>
          <span class="rx-field-hint">{item.description}</span>
          {#if item.id === 'person' || item.id === 'address'}
            <span class="rx-field-hint">
              Needs <a class="privacy-ner-ref" href="#privacy-ner-heading">Name and address detection</a> enabled below.
            </span>
          {/if}
        </div>
      {/each}
    </div>
  </fieldset>
</PrivacySection>

<style>
  .privacy-locked {
    display: grid;
    gap: 0.35rem;
    padding: 0.7rem 0.85rem;
    border: 1px solid var(--rx-border);
    border-radius: 0.55rem;
    background: var(--rx-surface-muted);
  }

  .privacy-locked-row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: center;
    justify-content: space-between;
  }

  .privacy-locked-label {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    font-weight: 700;
    color: var(--rx-text-soft);
  }

  .privacy-categories {
    margin: 0;
    padding: 0;
    border: 0;
    min-width: 0;
  }

  .privacy-legend {
    padding: 0;
    margin-bottom: 0.65rem;
    font-size: 0.85rem;
    font-weight: 700;
    color: var(--rx-text-soft);
  }

  .privacy-category-grid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 0.85rem;
  }

  .privacy-category-item {
    min-width: 0;
  }

  .privacy-category-item select {
    width: 100%;
    min-width: 0;
    box-sizing: border-box;
  }

  .privacy-ner-ref {
    color: var(--rx-accent);
    text-decoration: underline;
    text-underline-offset: 2px;
  }

  @media (max-width: 640px) {
    .privacy-category-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
