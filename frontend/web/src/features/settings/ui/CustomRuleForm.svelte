<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import {
    isPrivacyCategory,
    PRIVACY_CATEGORY_META,
    type CustomRuleDraft,
    type RuleFormErrors
  } from '../logic/privacy-pure';

  interface Props {
    open: boolean;
    editing: boolean;
    draft: CustomRuleDraft;
    formErrors: RuleFormErrors;
    checking: boolean;
    onsubmit: () => void;
    onclose: () => void;
  }

  let {
    open,
    editing,
    draft = $bindable(),
    formErrors,
    checking,
    onsubmit,
    onclose
  }: Props = $props();

  function handleDialogKeydown(event: KeyboardEvent) {
    // Enter in a text input must not submit the surrounding settings form.
    if (event.key === 'Enter' && (event.target as HTMLElement).tagName === 'INPUT') {
      event.preventDefault();
      onsubmit();
    }
  }
</script>

<ModalDialog {open} title={editing ? 'Edit custom rule' : 'Add custom rule'} size="md" {onclose}>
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
      <span class="rx-field-hint">One per line, 3 or more characters, up to 20. Not case sensitive. The regex runs only on text that holds one of these keywords.</span>
    </div>
    <div class="rx-field">
      <label for="custom-rule-regex">Regex</label>
      <input
        id="custom-rule-regex"
        type="text"
        autocomplete="off"
        spellcheck="false"
        aria-invalid={formErrors.regex ? 'true' : undefined}
        aria-describedby={`custom-rule-regex-hint${formErrors.regex ? ' custom-rule-regex-error' : ''}`}
        bind:value={draft.regex}
      />
      <span class="rx-field-hint" id="custom-rule-regex-hint">Rust regex syntax, up to 500 characters.</span>
      {#if formErrors.regex}
        <p class="custom-rule-error" id="custom-rule-regex-error" role="alert">{formErrors.regex}</p>
      {/if}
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
    {#if formErrors.form}
      <p class="custom-rule-error" role="alert">{formErrors.form}</p>
    {/if}
    <div class="rx-actions rx-modal-actions">
      <Button variant="secondary" onclick={onclose}>Cancel</Button>
      <Button loading={checking} loadingLabel="Checking…" onclick={onsubmit}>
        {editing ? 'Update rule' : 'Add rule'}
      </Button>
    </div>
  </div>
</ModalDialog>

<style>
  .custom-rule-toggle {
    display: inline-flex;
    gap: 0.4rem;
    align-items: center;
    font-size: 0.85rem;
    color: var(--rx-text-soft);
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
