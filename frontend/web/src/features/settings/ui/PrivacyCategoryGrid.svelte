<script lang="ts">
  import {
    PRIVACY_CATEGORY_META,
    type PrivacyCategories,
    type PrivacyCategory
  } from '../logic/privacy-pure';

  interface Props {
    categories: PrivacyCategories;
    busy: boolean;
    onchange: (category: PrivacyCategory, value: string) => void;
  }

  let { categories, busy, onchange }: Props = $props();
</script>

<fieldset class="privacy-categories" disabled={busy}>
  <legend class="privacy-legend">Category actions</legend>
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
      </div>
    {/each}
  </div>
</fieldset>

<style>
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

  @media (max-width: 640px) {
    .privacy-category-grid {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
