<script lang="ts">
  import { Pencil, Plus, Trash2 } from '@lucide/svelte';
  import CustomRuleForm from './CustomRuleForm.svelte';
  import CustomRulesIo from './CustomRulesIo.svelte';
  import { scanPrivacyText } from '../services/settings-api';
  import {
    CUSTOM_RULE_LIMITS,
    emptyRuleDraft,
    PRIVACY_CATEGORY_META,
    ruleFormErrors,
    ruleToDraft,
    prepareDraftRule,
    ruleFindingCountText,
    type CustomRuleDraft,
    type RuleFormErrors,
    type PrivacyCustomRule
  } from '../logic/privacy-pure';

  interface Props {
    rules: PrivacyCustomRule[];
    busy: boolean;
    /** Rule id named by the last server error, shown under that rule. */
    errorRuleId: string | null;
    errorText: string;
    /** 7-day findings per rule key, or null when the findings fetch failed. */
    counts?: Record<string, number> | null;
    onchange: (rules: PrivacyCustomRule[]) => void;
  }

  let { rules, busy, errorRuleId, errorText, counts = null, onchange }: Props = $props();

  let dialogOpen = $state(false);
  let editingId = $state<string | null>(null);
  let draft = $state<CustomRuleDraft>(emptyRuleDraft());
  let formErrors = $state<RuleFormErrors>({});
  let checking = $state(false);

  function categoryLabel(id: string): string {
    return PRIVACY_CATEGORY_META.find((c) => c.id === id)?.label ?? id;
  }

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

<div class="custom-rules" data-testid="custom-rules">
  <div class="custom-rules-head">
    <div>
      <h3 class="custom-rules-title">Custom rules</h3>
      <p class="rx-muted custom-rules-copy">
        A rule runs its regex only on text that holds one of its keywords. Matches follow the
        action of the rule category.
      </p>
    </div>
    <button
      class="rx-btn secondary small"
      type="button"
      disabled={busy || rules.length >= CUSTOM_RULE_LIMITS.maxRules}
      onclick={openAdd}
    >
      <Plus size={14} />
      <span>Add rule</span>
    </button>
  </div>
  <CustomRulesIo {rules} {busy} onimport={onchange} />

  {#if rules.length === 0}
    <p class="rx-muted custom-rules-empty">No custom rules.</p>
  {:else}
    <ul class="custom-rule-list">
      {#each rules as rule (rule.id)}
        <li class="custom-rule" data-rule-id={rule.id}>
          <div class="custom-rule-main">
            <div class="custom-rule-name">
              <code>{rule.id}</code>
              <span class="rx-badge">{categoryLabel(rule.category)}</span>
              {#if !rule.enabled}
                <span class="rx-badge off">Disabled</span>
              {/if}
            </div>
            <span class="rx-field-hint">
              {rule.keywords.length}
              {rule.keywords.length === 1 ? 'keyword' : 'keywords'} · Findings (7 days):
              <span data-testid="rule-finding-count">{ruleFindingCountText(counts, rule.id)}</span>
            </span>
          </div>
          <label class="custom-rule-toggle">
            <input
              type="checkbox"
              checked={rule.enabled}
              disabled={busy}
              onchange={(e) => toggleRule(rule.id, (e.currentTarget as HTMLInputElement).checked)}
            />
            <span>Enabled</span>
          </label>
          <div class="custom-rule-actions">
            <button
              class="rx-btn secondary small"
              type="button"
              disabled={busy}
              aria-label={`Edit rule ${rule.id}`}
              onclick={() => openEdit(rule)}
            >
              <Pencil size={14} />
            </button>
            <button
              class="rx-btn danger small"
              type="button"
              disabled={busy}
              aria-label={`Delete rule ${rule.id}`}
              onclick={() => removeRule(rule.id)}
            >
              <Trash2 size={14} />
            </button>
          </div>
          {#if errorRuleId === rule.id && errorText}
            <p class="custom-rule-error" role="alert">{errorText}</p>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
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
  .custom-rules {
    display: grid;
    gap: 0.75rem;
    min-width: 0;
  }

  .custom-rules-head {
    display: flex;
    flex-wrap: wrap;
    gap: 0.75rem;
    align-items: flex-start;
    justify-content: space-between;
  }

  .custom-rules-title {
    margin: 0;
    font-size: 0.85rem;
    font-weight: 700;
    color: var(--rx-text-soft);
  }

  .custom-rules-copy,
  .custom-rules-empty {
    margin: 0.2rem 0 0;
    font-size: 0.82rem;
  }

  .custom-rule-list {
    display: grid;
    gap: 0.5rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .custom-rule {
    display: flex;
    flex-wrap: wrap;
    gap: 0.6rem 0.85rem;
    align-items: center;
    border: 1px solid var(--rx-border);
    border-radius: 0.5rem;
    padding: 0.6rem 0.75rem;
    background: var(--rx-surface-muted);
    min-width: 0;
  }

  .custom-rule-main {
    display: grid;
    gap: 0.25rem;
    flex: 1 1 12rem;
    min-width: 0;
  }

  .custom-rule-name {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    align-items: center;
    min-width: 0;
  }

  .custom-rule-name code {
    overflow-wrap: anywhere;
    color: var(--rx-text);
  }

  .custom-rule-toggle {
    display: inline-flex;
    gap: 0.4rem;
    align-items: center;
    font-size: 0.85rem;
    color: var(--rx-text-soft);
  }

  .custom-rule-actions {
    display: flex;
    gap: 0.4rem;
  }

  .custom-rule-error {
    flex: 1 0 100%;
    margin: 0;
    font-size: 0.82rem;
    color: var(--rx-danger);
    overflow-wrap: anywhere;
  }
</style>
