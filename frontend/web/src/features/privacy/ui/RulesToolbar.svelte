<script lang="ts">
  import { PRIVACY_CATEGORY_META } from '../../settings/logic/privacy-types';
  import type { RuleFilter } from '../logic/rules-table';

  interface Props {
    filter: RuleFilter;
    changedCount: number;
  }

  let { filter = $bindable(), changedCount }: Props = $props();
</script>

<div class="rx-field toolbar">
  <input
    type="search"
    autocomplete="off"
    spellcheck="false"
    placeholder="Search rules"
    aria-label="Search rules"
    bind:value={filter.query}
    onkeydown={(e) => e.key === 'Enter' && e.preventDefault()}
  />
  <select aria-label="Data type" bind:value={filter.category}>
    <option value="">All data types</option>
    {#each PRIVACY_CATEGORY_META as meta (meta.id)}
      <option value={meta.id}>{meta.label}</option>
    {/each}
  </select>
  <label class="changed-only">
    <input type="checkbox" bind:checked={filter.changedOnly} />
    Changed only ({changedCount})
  </label>
</div>

<style>
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    gap: 0.6rem 0.75rem;
    align-items: center;
  }

  .toolbar input[type='search'] {
    flex: 1 1 14rem;
    min-width: 0;
    box-sizing: border-box;
  }

  .toolbar select {
    flex: 0 1 12rem;
    min-width: 0;
  }

  .changed-only {
    display: inline-flex;
    gap: 0.45rem;
    align-items: center;
    min-height: 2.75rem;
    font-size: 0.85rem;
    font-weight: 400;
    color: var(--rx-text);
    cursor: pointer;
  }

  .changed-only input {
    width: 1.1rem;
    min-height: 0;
    height: 1.1rem;
    padding: 0;
    accent-color: var(--rx-accent);
  }

  @media (max-width: 640px) {
    .toolbar select {
      flex: 1 1 100%;
    }
  }
</style>
