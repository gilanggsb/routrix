<script lang="ts">
  import { Plus, X } from '@lucide/svelte';
  import {
    addControlEntry,
    removeControlEntry,
    type ControlField,
    type ControlKind,
    type PrivacyControls
  } from '../logic/privacy-pure';

  interface Props {
    controls: PrivacyControls;
    busy: boolean;
    /** Error from the last save, with the field it names. */
    serverError: { field: ControlField; reason: string } | null;
    onchange: (next: PrivacyControls) => void;
  }

  let { controls, busy, serverError, onchange }: Props = $props();

  const KINDS: { kind: ControlKind; field: ControlField; label: string; hint: string; placeholder: string }[] = [
    {
      kind: 'disabled',
      field: 'disabledRules',
      label: 'Disabled rules',
      hint: 'Catalog rule ids to switch off, such as generic-api-key. Credential rules cannot be disabled.',
      placeholder: 'Rule id'
    },
    {
      kind: 'literal',
      field: 'allowlist.literals',
      label: 'Allowed values',
      hint: 'Exact values the firewall must not report.',
      placeholder: 'Exact value'
    },
    {
      kind: 'regex',
      field: 'allowlist.regex',
      label: 'Allowed patterns',
      hint: 'A finding is skipped when this regex matches inside it. Not anchored.',
      placeholder: 'Regex'
    }
  ];

  let inputs = $state<Record<ControlKind, string>>({ disabled: '', literal: '', regex: '' });
  let localErrors = $state<Partial<Record<ControlKind, string>>>({});

  function listFor(kind: ControlKind): string[] {
    if (kind === 'disabled') return controls.disabledRules;
    return kind === 'literal' ? controls.allowlist.literals : controls.allowlist.regex;
  }

  function errorFor(kind: ControlKind, field: ControlField): string {
    if (localErrors[kind]) return localErrors[kind] ?? '';
    if (!serverError) return '';
    // A server error on the whole allowlist shows under the first allowlist input.
    const matches = serverError.field === field || (serverError.field === 'allowlist' && kind === 'literal');
    return matches ? serverError.reason : '';
  }

  function add(kind: ControlKind) {
    const result = addControlEntry(controls, kind, inputs[kind]);
    if (result.error !== null) {
      localErrors = { ...localErrors, [kind]: result.error };
      return;
    }
    localErrors = { ...localErrors, [kind]: undefined };
    inputs[kind] = '';
    onchange(result.controls);
  }

  function remove(kind: ControlKind, value: string) {
    onchange(removeControlEntry(controls, kind, value));
  }

  function handleKeydown(event: KeyboardEvent, kind: ControlKind) {
    // Enter adds the entry. It must not submit the surrounding settings form.
    if (event.key !== 'Enter') return;
    event.preventDefault();
    add(kind);
  }
</script>

<fieldset class="rule-controls" disabled={busy} data-testid="privacy-rule-controls">
  <legend class="rule-controls-legend">Rule controls</legend>
  {#each KINDS as item}
    {@const error = errorFor(item.kind, item.field)}
    {@const list = listFor(item.kind)}
    <div class="rx-field rule-controls-group" data-kind={item.kind}>
      <label for={`rule-controls-${item.kind}`}>{item.label}</label>
      <div class="rule-controls-add">
        <input
          id={`rule-controls-${item.kind}`}
          type="text"
          autocomplete="off"
          spellcheck="false"
          placeholder={item.placeholder}
          aria-invalid={error ? 'true' : undefined}
          aria-describedby={`rule-controls-${item.kind}-hint${error ? ` rule-controls-${item.kind}-error` : ''}`}
          bind:value={inputs[item.kind]}
          onkeydown={(e) => handleKeydown(e, item.kind)}
        />
        <button
          class="rx-btn secondary"
          type="button"
          aria-label={`Add to ${item.label.toLowerCase()}`}
          onclick={() => add(item.kind)}
        >
          <Plus size={15} />
          <span>Add</span>
        </button>
      </div>
      <span class="rx-field-hint" id={`rule-controls-${item.kind}-hint`}>{item.hint}</span>
      {#if error}
        <p class="rule-controls-error" id={`rule-controls-${item.kind}-error`} role="alert">{error}</p>
      {/if}
      {#if list.length > 0}
        <ul class="rule-controls-list" aria-label={`${item.label} list`}>
          {#each list as value}
            <li class="rule-controls-item">
              <code>{value}</code>
              <button
                class="rule-controls-remove"
                type="button"
                aria-label={`Remove ${value}`}
                onclick={() => remove(item.kind, value)}
              >
                <X size={14} />
              </button>
            </li>
          {/each}
        </ul>
      {/if}
    </div>
  {/each}
</fieldset>

<style>
  .rule-controls {
    display: grid;
    gap: 1rem;
    margin: 0;
    padding: 0;
    border: 0;
    min-width: 0;
  }

  .rule-controls-legend {
    padding: 0;
    margin-bottom: 0.65rem;
    font-size: 0.85rem;
    font-weight: 700;
    color: var(--rx-text-soft);
  }

  .rule-controls-group {
    min-width: 0;
  }

  .rule-controls-add {
    display: flex;
    gap: 0.5rem;
    min-width: 0;
  }

  .rule-controls-add input {
    flex: 1 1 auto;
    min-width: 0;
    box-sizing: border-box;
  }

  .rule-controls-error {
    margin: 0;
    font-size: 0.82rem;
    color: var(--rx-danger);
    overflow-wrap: anywhere;
  }

  .rule-controls-list {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    margin: 0.35rem 0 0;
    padding: 0;
    list-style: none;
  }

  .rule-controls-item {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    max-width: 100%;
    padding: 0.15rem 0.2rem 0.15rem 0.55rem;
    border: 1px solid var(--rx-border);
    border-radius: 999px;
    background: var(--rx-input-bg);
    font-size: 0.82rem;
    overflow-wrap: anywhere;
  }

  .rule-controls-remove {
    display: inline-grid;
    place-items: center;
    padding: 0.2rem;
    border: 0;
    border-radius: 999px;
    background: transparent;
    color: var(--rx-text-soft);
    cursor: pointer;
  }

  .rule-controls-remove:hover {
    color: var(--rx-danger);
  }

  .rule-controls-remove:focus-visible {
    outline: 2px solid var(--rx-accent);
    outline-offset: 1px;
  }

  @media (max-width: 640px) {
    .rule-controls-add {
      flex-direction: column;
    }
  }
</style>
