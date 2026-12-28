<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import type { Snippet } from 'svelte';
  import { Plus, X } from '@lucide/svelte';
  import PrivacySection from './PrivacySection.svelte';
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
    /** Per-rule actions, shown under the controls in the same card. */
    children?: Snippet;
  }

  let { controls, busy, serverError, onchange, children }: Props = $props();

  const KINDS: { kind: ControlKind; field: ControlField; label: string; hint: string; placeholder: string; showLabel: boolean }[] = [
    {
      kind: 'disabled',
      field: 'disabledRules',
      label: 'Disabled rules',
      hint: '',
      placeholder: 'Rule id, such as catalog-slack-bot-token',
      showLabel: false
    },
    {
      kind: 'literal',
      field: 'allowlist.literals',
      label: 'Literals',
      hint: 'Exact values the firewall must not report.',
      placeholder: 'Exact value',
      showLabel: true
    },
    {
      kind: 'regex',
      field: 'allowlist.regex',
      label: 'Regex patterns',
      hint: 'A finding is skipped when this regex matches inside it. Not anchored.',
      placeholder: 'Regex',
      showLabel: true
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

{#snippet group(item: (typeof KINDS)[number])}
  {@const error = errorFor(item.kind, item.field)}
  {@const list = listFor(item.kind)}
  <div class="rx-field rule-controls-group" data-kind={item.kind}>
    {#if item.showLabel}
      <label for={`rule-controls-${item.kind}`}>{item.label}</label>
    {/if}
    <div class="rule-controls-add">
      <input
        id={`rule-controls-${item.kind}`}
        type="text"
        autocomplete="off"
        spellcheck="false"
        placeholder={item.placeholder}
        aria-label={item.showLabel ? undefined : item.label}
        aria-invalid={error ? 'true' : undefined}
        aria-describedby={`rule-controls-${item.kind}-hint${error ? ` rule-controls-${item.kind}-error` : ''}`}
        bind:value={inputs[item.kind]}
        onkeydown={(e) => handleKeydown(e, item.kind)}
      />
      <Button
        variant="secondary"
        icon={Plus}
        aria-label={`Add to ${item.label.toLowerCase()}`}
        onclick={() => add(item.kind)}
      >
        Add
      </Button>
    </div>
    {#if item.hint}
      <span class="rx-field-hint" id={`rule-controls-${item.kind}-hint`}>{item.hint}</span>
    {/if}
    {#if error}
      <p class="rule-controls-error" id={`rule-controls-${item.kind}-error`} role="alert">{error}</p>
    {/if}
    {#if list.length > 0}
      <ul class="rule-controls-list" aria-label={`${item.label} list`}>
        {#each list as value}
          <li class="rule-controls-item">
            <code>{value}</code>
            <Button
              class="rule-controls-remove"
              aria-label={`Remove ${value}`}
              onclick={() => remove(item.kind, value)}
            >
              <X size={14} />
            </Button>
          </li>
        {/each}
      </ul>
    {/if}
  </div>
{/snippet}

<PrivacySection
  id="privacy-rule-controls-heading"
  title="Rule controls"
  hint="Turn off noisy catalog rules, allow known safe text, or give one rule its own action."
>
  <fieldset
    class="rule-controls"
    disabled={busy}
    aria-labelledby="privacy-rule-controls-heading"
    data-testid="privacy-rule-controls"
  >
    <div class="rule-controls-column">
      <div>
        <h3 class="rule-controls-heading">Disabled catalog rules</h3>
        <p class="rx-field-hint" id="rule-controls-disabled-hint">
          These rules never fire. Credential rules cannot be disabled.
        </p>
      </div>
      {@render group(KINDS[0])}
    </div>
    <div class="rule-controls-column">
      <div>
        <h3 class="rule-controls-heading">Allowlist</h3>
        <p class="rx-field-hint">Text matching these is never flagged.</p>
      </div>
      {@render group(KINDS[1])}
      {@render group(KINDS[2])}
    </div>
  </fieldset>
  {#if children}
    <div class="rule-controls-more">{@render children()}</div>
  {/if}
</PrivacySection>

<style>
  .rule-controls {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 1.25rem 1.5rem;
    margin: 0;
    padding: 0;
    border: 0;
    min-width: 0;
  }

  .rule-controls-more {
    padding-top: 1rem;
    border-top: 1px solid var(--rx-border);
  }

  .rule-controls-column {
    display: grid;
    gap: 1rem;
    align-content: start;
    min-width: 0;
  }

  .rule-controls-heading {
    margin: 0;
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

  .rule-controls :global(.rx-btn.rule-controls-remove) {
    display: inline-grid;
    place-items: center;
    min-height: 0;
    padding: 0.2rem;
    border: 0;
    border-radius: 999px;
    background: transparent;
    color: var(--rx-text-soft);
    cursor: pointer;
  }

  .rule-controls :global(.rx-btn.rule-controls-remove:hover) {
    color: var(--rx-danger);
  }

  .rule-controls :global(.rx-btn.rule-controls-remove:focus-visible) {
    outline: 2px solid var(--rx-accent);
    outline-offset: 1px;
  }

  @media (max-width: 860px) {
    .rule-controls {
      grid-template-columns: minmax(0, 1fr);
    }
  }

  @media (max-width: 640px) {
    .rule-controls-add {
      flex-direction: column;
    }
  }
</style>
