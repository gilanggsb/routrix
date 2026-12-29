<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { Plus } from '@lucide/svelte';
  import CustomRuleForm from './CustomRuleForm.svelte';
  import CustomRulesIo from './CustomRulesIo.svelte';
  import PrivacySection from './PrivacySection.svelte';
  import RulesTable from '../../privacy/ui/RulesTable.svelte';
  import RulesToolbar from '../../privacy/ui/RulesToolbar.svelte';
  import {
    choiceOf,
    countChanged,
    filterRules,
    mergeRuleList,
    type RuleChoice,
    type RuleFilter,
    type ServerRule
  } from '../../privacy/logic/rules-table';
  import { scanPrivacyText } from '../services/settings-api';
  import {
    CUSTOM_RULE_LIMITS,
    emptyRuleDraft,
    ruleFormErrors,
    ruleToDraft,
    prepareDraftRule,
    type CustomRuleDraft,
    type PrivacyAction,
    type PrivacyCategories,
    type RuleFormErrors,
    type PrivacyCustomRule
  } from '../logic/privacy-pure';

  interface Props {
    rules: PrivacyCustomRule[];
    /** Draft category actions, shown as the action of each rule. */
    categories: PrivacyCategories;
    busy: boolean;
    /** Rule id named by the last server error, shown under that rule. */
    errorRuleId: string | null;
    errorText: string;
    /** 7-day findings per rule key, or null when the findings fetch failed. */
    counts?: Record<string, number> | null;
    /** Built-in and catalog rules from the server. Empty until loaded. */
    serverRules: ServerRule[];
    listFailed: boolean;
    /** Draft rule ids switched off, and draft rows with their own action. */
    disabledRules: string[];
    actionRows: { id: string; action: PrivacyAction }[];
    /** Message about the per-rule actions: client check or server reason. */
    actionProblem: string;
    filter: RuleFilter;
    onchange: (rules: PrivacyCustomRule[]) => void;
    onchoice: (key: string, choice: RuleChoice) => void;
  }

  let {
    rules,
    categories,
    busy,
    errorRuleId,
    errorText,
    counts = null,
    serverRules,
    listFailed,
    disabledRules,
    actionRows,
    actionProblem,
    filter = $bindable(),
    onchange,
    onchoice
  }: Props = $props();

  // Lookups are built once per change, so a row costs O(1) and 500 rules stay cheap.
  let disabledSet = $derived(new Set(disabledRules));
  let actionMap = $derived(new Map(actionRows.map((row) => [row.id.trim(), row.action])));
  let choice = $derived((key: string) => choiceOf(key, disabledSet, actionMap));
  let items = $derived(
    mergeRuleList(serverRules, rules, [...new Set([...disabledRules, ...actionMap.keys()])].filter(Boolean))
  );
  let changedCount = $derived(countChanged(items, choice));
  let filtered = $derived(filterRules(items, filter, choice));

  let dialogOpen = $state(false);
  let editingId = $state<string | null>(null);
  let draft = $state<CustomRuleDraft>(emptyRuleDraft());
  let formErrors = $state<RuleFormErrors>({});
  let checking = $state(false);
  let importErrors = $state<string[]>([]);
  let importNotice = $state('');

  function openAdd() {
    editingId = null;
    draft = emptyRuleDraft();
    formErrors = {};
    dialogOpen = true;
  }

  /** Open the add dialog prefilled, for a rule drafted from a Test text finding. */
  export function openDraft(next: CustomRuleDraft) {
    if (busy || rules.length >= CUSTOM_RULE_LIMITS.maxRules) return;
    editingId = null;
    draft = { ...next };
    formErrors = {};
    dialogOpen = true;
  }

  function openEdit(rule: PrivacyCustomRule) {
    editingId = rule.id;
    draft = ruleToDraft(rule);
    formErrors = {};
    dialogOpen = true;
  }

  function closeDialog() {
    dialogOpen = false;
  }

  async function submitDraft() {
    if (checking) return;
    formErrors = {};
    const prepared = prepareDraftRule(draft, rules, editingId);
    if (prepared.error !== null) {
      formErrors = ruleFormErrors(prepared.error);
      return;
    }
    const rule = prepared.rule;
    // The server compiles the regex: an empty-text scan with only this rule checks it.
    checking = true;
    const result = await scanPrivacyText('', [rule]);
    checking = false;
    if (!result.ok) {
      formErrors = ruleFormErrors(result.error);
      return;
    }
    if (!dialogOpen) return;
    onchange(
      editingId === null ? [...rules, rule] : rules.map((r) => (r.id === editingId ? rule : r))
    );
    dialogOpen = false;
  }

  function removeRule(id: string) {
    onchange(rules.filter((r) => r.id !== id));
  }
</script>

<div data-testid="custom-rules">
  <PrivacySection
    id="privacy-custom-rules-heading"
    title="Rules"
    hint={`Each rule follows its data type. Change one to turn it off or give it its own action.${changedCount > 0 ? ` ${changedCount} changed.` : ''}`}
  >
    {#snippet aside()}
      <div class="custom-rules-actions">
        <CustomRulesIo
          {rules}
          {busy}
          onimport={onchange}
          bind:errors={importErrors}
          bind:notice={importNotice}
        >
          <Button
            size="sm"
            icon={Plus}
            disabled={busy || rules.length >= CUSTOM_RULE_LIMITS.maxRules}
            onclick={openAdd}
          >
            Add custom rule
          </Button>
        </CustomRulesIo>
      </div>
    {/snippet}

    {#if importErrors.length > 0}
      <div class="rx-banner error" role="alert" data-testid="rules-import-errors">
        <p class="import-title">Import failed. Nothing was changed.</p>
        <ul class="import-errors">
          {#each importErrors as message (message)}
            <li>{message}</li>
          {/each}
        </ul>
      </div>
    {:else if importNotice}
      <p class="rx-muted import-notice" role="status" data-testid="rules-import-notice">{importNotice}</p>
    {/if}

    {#if listFailed}
      <p class="rx-muted import-notice" role="status">
        The list of built-in and catalog rules did not load. Reload the page to try again.
      </p>
    {/if}
    {#if actionProblem}
      <p class="rule-problem" role="alert">{actionProblem}</p>
    {/if}

    <RulesToolbar bind:filter {changedCount} />
    <RulesTable
      items={filtered}
      {categories}
      {choice}
      {counts}
      {busy}
      resetKey={`${filter.query}|${filter.category}|${filter.changedOnly}`}
      {errorRuleId}
      {errorText}
      {onchoice}
      onedit={openEdit}
      onremove={removeRule}
    />
  </PrivacySection>
</div>

<CustomRuleForm
  open={dialogOpen}
  editing={editingId !== null}
  bind:draft
  {formErrors}
  {checking}
  onsubmit={() => void submitDraft()}
  onclose={closeDialog}
/>

<style>
  .custom-rules-actions {
    min-width: 0;
  }

  .import-title {
    margin: 0 0 0.25rem;
    font-weight: 600;
  }

  .import-errors {
    margin: 0;
    padding-left: 1.1rem;
    overflow-wrap: anywhere;
  }

  .import-notice {
    margin: 0;
    font-size: 0.82rem;
  }

  .rule-problem {
    margin: 0;
    font-size: 0.82rem;
    color: var(--rx-danger);
    overflow-wrap: anywhere;
  }

  @media (max-width: 640px) {
    .custom-rules-actions :global(.rx-btn) {
      min-height: 2.75rem;
    }

    .custom-rules-actions :global(.more-menu.boxed .rx-icon-btn) {
      width: 2.75rem;
      height: 2.75rem;
    }
  }
</style>
