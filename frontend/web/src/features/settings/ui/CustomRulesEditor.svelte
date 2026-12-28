<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { Plus } from '@lucide/svelte';
  import CustomRuleForm from './CustomRuleForm.svelte';
  import CustomRulesIo from './CustomRulesIo.svelte';
  import CustomRulesTable from './CustomRulesTable.svelte';
  import PrivacySection from './PrivacySection.svelte';
  import { scanPrivacyText } from '../services/settings-api';
  import {
    CUSTOM_RULE_LIMITS,
    emptyRuleDraft,
    ruleFormErrors,
    ruleToDraft,
    prepareDraftRule,
    type CustomRuleDraft,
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
    onchange: (rules: PrivacyCustomRule[]) => void;
  }

  let { rules, categories, busy, errorRuleId, errorText, counts = null, onchange }: Props = $props();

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

  function toggleRule(id: string, enabled: boolean) {
    onchange(rules.map((r) => (r.id === id ? { ...r, enabled } : r)));
  }
</script>

<div data-testid="custom-rules">
  <PrivacySection
    id="privacy-custom-rules-heading"
    title="Custom rules"
    hint="A rule runs its regex only on text that holds one of its keywords. Matches follow the action of the rule category. Findings count covers the last 7 days."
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
            Add rule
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

    {#if rules.length === 0}
      <p class="rx-muted custom-rules-empty">
        No custom rules. Add one, or import a JSON file.
      </p>
    {:else}
      <CustomRulesTable
        {rules}
        {categories}
        {busy}
        {errorRuleId}
        {errorText}
        {counts}
        onedit={openEdit}
        onremove={removeRule}
        ontoggle={toggleRule}
      />
    {/if}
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

  .custom-rules-empty {
    margin: 0;
    padding: 1rem;
    border: 1px dashed var(--rx-border-strong);
    border-radius: 0.7rem;
  }

  @media (max-width: 640px) {
    .custom-rules-actions :global(.rx-btn) {
      min-height: 2.75rem;
    }
  }
</style>
