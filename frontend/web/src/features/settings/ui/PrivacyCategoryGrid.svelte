<script lang="ts">
  import { onMount } from 'svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import CategorySegmentList from '../../privacy/ui/CategorySegmentList.svelte';
  import CategorySummary from '../../privacy/ui/CategorySummary.svelte';
  import NerConfirmDialog from '../../privacy/ui/NerConfirmDialog.svelte';
  import NerRemoveDialog from '../../privacy/ui/NerRemoveDialog.svelte';
  import NerRow from '../../privacy/ui/NerRow.svelte';
  import { ruleDiffByCategory } from '../../privacy/logic/privacy-summary';
  import type { ServerRule } from '../../privacy/logic/rules-table';
  import { customRuleFindingKey } from '../logic/privacy-rules-io';
  import type { createNerDraft } from '../../privacy/state/ner-draft.svelte';
  import { createNerModelState } from '../../privacy/state/ner-model-state.svelte';
  import {
    PRIVACY_CATEGORIES,
    type PrivacyCategories,
    type PrivacyCategory,
    type PrivacyCustomRule,
    type PrivacyMode,
    type PrivacyNerConfig
  } from '../logic/privacy-pure';
  import PrivacySection from './PrivacySection.svelte';

  interface Props {
    /** Draft actions. */
    categories: PrivacyCategories;
    /** Saved actions, for the "(changed)" marker and the hint. */
    saved: PrivacyCategories;
    /** Saved mode. Off hides the list. */
    mode: PrivacyMode;
    nerDraft: ReturnType<typeof createNerDraft>;
    savedNer: PrivacyNerConfig;
    /** True only during a full-page settings action (import database, restart). */
    locked?: boolean;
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
    nerDraft,
    savedNer,
    locked = false,
    ruleIds,
    serverRules,
    customRules,
    onchange,
    onseerules
  }: Props = $props();

  const model = createNerModelState({
    locked: () => locked,
    idleUnloadMinutes: () => savedNer.idleUnloadMinutes,
    ondownloaded: () => nerDraft.setEnabled(true)
  });

  let customize = $state(false);
  // Type of each built-in and catalog rule. Stays empty when the list cannot load.
  let ruleTypes = $derived(new Map(serverRules.map((rule) => [rule.id, rule.category])));

  onMount(() => model.mount());

  let off = $derived(mode === 'off');
  let nerOn = $derived(model.status?.state === 'ready' && nerDraft.value.enabled);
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
      <CategorySegmentList {categories} {saved} {nerOn} {ruleDiff} {onchange} {onseerules} />
    {:else}
      <CategorySummary {categories} {nerOn} ruleCount={ruleIds.length} {changed} onseerules={() => onseerules()} />
    {/if}
  {/if}

  <NerRow
    {model}
    draft={nerDraft.value}
    onenabled={nerDraft.setEnabled}
    onpreset={nerDraft.setPreset}
    onconcurrency={nerDraft.setConcurrency}
  />
</PrivacySection>

<NerConfirmDialog
  open={model.confirmDialogOpen}
  details={model.confirmDetails}
  busy={model.isBusy}
  confirming={model.isRunning('download')}
  confirmingLabel={model.downloadLabel}
  onclose={model.closeConfirmDialog}
  onconfirm={() => void model.confirmDownload()}
/>

<NerRemoveDialog
  open={model.removeDialogOpen}
  model={model.confirmDetails.model}
  busy={model.isBusy}
  removing={model.isRunning('remove')}
  onclose={model.closeRemoveDialog}
  onconfirm={() => void model.confirmRemove()}
/>
