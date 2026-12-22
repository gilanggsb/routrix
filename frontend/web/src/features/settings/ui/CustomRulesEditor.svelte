<script lang="ts">
  import { Pencil, Plus, Trash2 } from '@lucide/svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import { scanPrivacyText } from '../services/settings-api';
  import {
    CUSTOM_RULE_LIMITS,
    draftToRule,
    emptyRuleDraft,
    isPrivacyCategory,
    PRIVACY_CATEGORY_META,
    ruleDialogError,
    ruleToDraft,
    validateCustomRule,
    type CustomRuleDraft,
    type PrivacyCustomRule
  } from '../logic/privacy-pure';

  interface Props {
    rules: PrivacyCustomRule[];
    busy: boolean;
    /** Rule id named by the last server error, shown under that rule. */
    errorRuleId: string | null;
    errorText: string;
    onchange: (rules: PrivacyCustomRule[]) => void;
  }

  let { rules, busy, errorRuleId, errorText, onchange }: Props = $props();

  let dialogOpen = $state(false);
  let editingId = $state<string | null>(null);
  let draft = $state<CustomRuleDraft>(emptyRuleDraft());
  let formError = $state('');
  let checking = $state(false);

  function categoryLabel(id: string): string {
    return PRIVACY_CATEGORY_META.find((c) => c.id === id)?.label ?? id;
  }

  function openAdd() {
    editingId = null;
    draft = emptyRuleDraft();
    formError = '';
    dialogOpen = true;
  }

  function openEdit(rule: PrivacyCustomRule) {
    editingId = rule.id;
    draft = ruleToDraft(rule);
    formError = '';
    dialogOpen = true;
  }

  function closeDialog() {
    dialogOpen = false;
  }

  async function submitDraft() {
    if (checking) return;
    formError = '';
    const rule = draftToRule(draft);
    const others = rules.filter((r) => r.id !== editingId).map((r) => r.id);
    if (editingId === null && rules.length >= CUSTOM_RULE_LIMITS.maxRules) {
      formError = 'At most 50 custom rules.';
      return;
    }
    const problem = validateCustomRule(rule, others);
    if (problem) {
      formError = problem;
      return;
    }
    // The server compiles the regex: an empty-text scan with only this rule checks it.
    checking = true;
    const result = await scanPrivacyText('', [rule]);
    checking = false;
    if (!result.ok) {
      formError = ruleDialogError(result.error);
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

  function handleDialogKeydown(event: KeyboardEvent) {
    // Enter in a text input must not submit the surrounding settings form.
    if (event.key === 'Enter' && (event.target as HTMLElement).tagName === 'INPUT') {
      event.preventDefault();
      void submitDraft();
    }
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
              {rule.keywords.length === 1 ? 'keyword' : 'keywords'}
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

<ModalDialog
  open={dialogOpen}
  title={editingId === null ? 'Add custom rule' : 'Edit custom rule'}
  size="md"
  onclose={closeDialog}
>
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="settings-modal-form custom-rule-form" onkeydown={handleDialogKeydown}>
    <div class="rx-field">
      <label for="custom-rule-id">Rule id</label>
      <input id="custom-rule-id" type="text" autocomplete="off" bind:value={draft.id} />
      <span class="rx-field-hint">Lowercase letters, digits, "-" or "_". Max 40.</span>
    </div>
    <div class="rx-field">
      <label for="custom-rule-keywords">Keywords</label>
      <textarea id="custom-rule-keywords" rows="3" bind:value={draft.keywordsText}></textarea>
      <span class="rx-field-hint">One per line, 3 or more characters, up to 20. Not case sensitive.</span>
    </div>
    <div class="rx-field">
      <label for="custom-rule-regex">Regex</label>
      <input
        id="custom-rule-regex"
        type="text"
        autocomplete="off"
        spellcheck="false"
        bind:value={draft.regex}
      />
      <span class="rx-field-hint">Rust regex syntax, up to 500 characters.</span>
    </div>
    <div class="rx-field">
      <label for="custom-rule-category">Category</label>
      <select
        id="custom-rule-category"
        value={draft.category}
        onchange={(e) => {
          const value = (e.currentTarget as HTMLSelectElement).value;
          if (isPrivacyCategory(value)) draft.category = value;
        }}
      >
        {#each PRIVACY_CATEGORY_META as item}
          <option value={item.id}>{item.label}</option>
        {/each}
      </select>
    </div>
    <label class="custom-rule-toggle">
      <input type="checkbox" bind:checked={draft.enabled} />
      <span>Enabled</span>
    </label>
    {#if formError}
      <p class="custom-rule-error" role="alert">{formError}</p>
    {/if}
    <div class="rx-actions rx-modal-actions">
      <button class="rx-btn secondary" type="button" onclick={closeDialog}>Cancel</button>
      <button class="rx-btn" type="button" disabled={checking} onclick={() => void submitDraft()}>
        {#if checking}Checking…{:else}{editingId === null ? 'Add rule' : 'Update rule'}{/if}
      </button>
    </div>
  </div>
</ModalDialog>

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

  .custom-rule-form {
    display: grid;
    gap: 0.85rem;
  }
</style>
