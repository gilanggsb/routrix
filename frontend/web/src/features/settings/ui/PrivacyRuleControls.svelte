<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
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
  }

  let { controls, busy, serverError, onchange }: Props = $props();

  type AllowKind = Exclude<ControlKind, 'disabled'>;
  const KIND_LABEL: Record<AllowKind, string> = { literal: 'Exact', regex: 'Pattern' };

  let input = $state('');
  let kind = $state<AllowKind>('literal');
  let localError = $state('');

  // Chips: exact values first, then patterns.
  let chips = $derived([
    ...controls.allowlist.literals.map((value) => ({ kind: 'literal' as AllowKind, value })),
    ...controls.allowlist.regex.map((value) => ({ kind: 'regex' as AllowKind, value }))
  ]);
  let serverReason = $derived(serverError?.field.startsWith('allowlist') ? serverError.reason : '');
  let error = $derived(localError || serverReason);

  function add() {
    const result = addControlEntry(controls, kind, input);
    if (result.error !== null) {
      localError = result.error;
      return;
    }
    localError = '';
    input = '';
    onchange(result.controls);
  }

  function handleKeydown(event: KeyboardEvent) {
    // Enter adds the entry. It must not submit the surrounding settings form.
    if (event.key !== 'Enter') return;
    event.preventDefault();
    add();
  }
</script>

<PrivacySection
  id="privacy-rule-controls-heading"
  title="Always allow"
  hint="Text that is never reported, like a test key you use on purpose."
>
  <fieldset class="allow" disabled={busy} aria-labelledby="privacy-rule-controls-heading" data-testid="privacy-rule-controls">
    <div class="rx-field allow-add">
      <input
        id="rule-controls-input"
        type="text"
        autocomplete="off"
        spellcheck="false"
        placeholder={kind === 'literal' ? 'Exact text, such as sk-test-0000' : 'Pattern, such as ^sk-test-'}
        aria-label="Text to allow"
        aria-invalid={error ? 'true' : undefined}
        aria-describedby={`rule-controls-hint${error ? ' rule-controls-error' : ''}`}
        bind:value={input}
        onkeydown={handleKeydown}
      />
      <select aria-label="Match type" bind:value={kind}>
        <option value="literal">{KIND_LABEL.literal}</option>
        <option value="regex">{KIND_LABEL.regex}</option>
      </select>
      <Button variant="secondary" icon={Plus} aria-label="Add to always allow list" onclick={add}>Add</Button>
    </div>
    <span class="rx-field-hint" id="rule-controls-hint">
      Exact matches the text as typed. Pattern is a regex, searched inside a finding and not anchored.
    </span>
    {#if error}
      <p class="allow-error" id="rule-controls-error" role="alert">{error}</p>
    {/if}
    {#if chips.length > 0}
      <ul class="allow-list" aria-label="Always allow list">
        {#each chips as chip (`${chip.kind}:${chip.value}`)}
          <li class="allow-item">
            <span class="rx-badge">{KIND_LABEL[chip.kind]}</span>
            <code>{chip.value}</code>
            <Button
              class="allow-remove"
              aria-label={`Remove ${chip.value}`}
              onclick={() => onchange(removeControlEntry(controls, chip.kind, chip.value))}
            >
              <X size={14} />
            </Button>
          </li>
        {/each}
      </ul>
    {:else}
      <span class="rx-field-hint">Nothing allowed yet.</span>
    {/if}
  </fieldset>
</PrivacySection>

<style>
  .allow {
    display: grid;
    gap: 0.6rem;
    margin: 0;
    padding: 0;
    border: 0;
    min-width: 0;
  }

  .allow-add {
    display: flex;
    gap: 0.5rem;
    min-width: 0;
  }

  .allow-add input {
    flex: 1 1 auto;
    min-width: 0;
    box-sizing: border-box;
  }

  .allow-add select {
    flex: none;
    width: auto;
  }

  .allow-error {
    margin: 0;
    font-size: 0.82rem;
    color: var(--rx-danger);
    overflow-wrap: anywhere;
  }

  .allow-list {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .allow-item {
    display: inline-flex;
    align-items: center;
    gap: 0.35rem;
    max-width: 100%;
    padding: 0.15rem 0.2rem 0.15rem 0.35rem;
    border: 1px solid var(--rx-border);
    border-radius: 999px;
    background: var(--rx-input-bg);
    font-size: 0.82rem;
    overflow-wrap: anywhere;
  }

  .allow :global(.rx-btn.allow-remove) {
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

  .allow :global(.rx-btn.allow-remove:hover) {
    color: var(--rx-danger);
  }

  .allow :global(.rx-btn.allow-remove:focus-visible) {
    outline: 2px solid var(--rx-accent);
    outline-offset: 1px;
  }

  @media (max-width: 640px) {
    .allow-add {
      flex-direction: column;
    }

    .allow-add select {
      width: 100%;
    }
  }
</style>
