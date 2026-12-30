<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import CategorySegmentList from '../../privacy/ui/CategorySegmentList.svelte';
  import CategorySummary from '../../privacy/ui/CategorySummary.svelte';
  import { DETECTION_NOTE, ruleDiffByCategory } from '../../privacy/logic/privacy-summary';
  import type { ServerRule } from '../../privacy/logic/rules-table';
  import { customRuleFindingKey } from '../logic/privacy-rules-io';
  import {
    PRIVACY_CATEGORIES,
    type PrivacyCategories,
    type PrivacyCategory,
    type PrivacyCustomRule,
    type PrivacyMode
  } from '../logic/privacy-pure';
  import PrivacySection from './PrivacySection.svelte';

  interface Props {
    /** Draft actions. */
    categories: PrivacyCategories;
    /** Saved actions, for the "(changed)" marker and the hint. */
    saved: PrivacyCategories;
    /** Saved mode. Off hides the list. */
    mode: PrivacyMode;
    /** Ids of rules with their own action or switched off, from the drafts. */
    ruleIds: string[];
    /** Built-in and catalog rules, to find the type of a rule with its own action. */
    serverRules: ServerRule[];
    customRules: PrivacyCustomRule[];
    onchange: (category: PrivacyCategory, value: string) => void;
    /** Open the Rules tab with Changed only on, for one type or for all. */
    onseerules: (category?: string) => void;
  }

  let {
    categories,
    saved,
    mode,
    ruleIds,
    serverRules,
    customRules,
    onchange,
    onseerules
  }: Props = $props();

  let customize = $state(false);
  // Type of each built-in and catalog rule. Stays empty when the list cannot load.
  let ruleTypes = $derived(new Map(serverRules.map((rule) => [rule.id, rule.category])));

  let off = $derived(mode === 'off');
  let changed = $derived(PRIVACY_CATEGORIES.some((key) => categories[key] !== saved[key]));
  let ruleDiff = $derived(
    ruleDiffByCategory(ruleIds, (id) => customRules.find((rule) => customRuleFindingKey(rule.id) === id)?.category ?? ruleTypes.get(id))
  );
</script>

<PrivacySection
  id="privacy-categories-heading"
  title="What to look for"
  hint={off
    ? 'Mode is Off, so nothing is checked.'
    : 'What happens to each type of data when it is found.'}
>
  {#snippet aside()}
    {#if !off}
      <Button variant="secondary" size="sm" aria-expanded={customize} onclick={() => (customize = !customize)}>
        {customize ? 'Done' : 'Customize per type'}
      </Button>
    {/if}
  {/snippet}

  {#if !off}
    {#if customize}
      <CategorySegmentList {categories} {saved} {ruleDiff} {onchange} {onseerules} />
    {:else}
      <CategorySummary {categories} ruleCount={ruleIds.length} {changed} onseerules={() => onseerules()} />
    {/if}
    <p class="rx-field-hint detection-note" data-testid="privacy-detection-note">{DETECTION_NOTE}</p>
  {/if}
</PrivacySection>

<style>
  .detection-note {
    max-width: 46rem;
    margin: 0;
  }
</style>
