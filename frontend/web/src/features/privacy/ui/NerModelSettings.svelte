<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import type { PrivacyNerConfig } from '../../settings/logic/privacy-types';
  import {
    MEMORY_CHOICES,
    SENSITIVITY_LABELS,
    SENSITIVITY_PRESETS,
    sensitivityPreset,
    type SensitivityPreset
  } from '../logic/privacy-summary';

  interface Props {
    draft: PrivacyNerConfig;
    disabled: boolean;
    onpreset: (preset: SensitivityPreset) => void;
    onconcurrency: (count: number) => void;
    onremove: () => void;
  }

  let { draft, disabled, onpreset, onconcurrency, onremove }: Props = $props();

  let current = $derived(sensitivityPreset(draft.thresholds));

  function choosePreset(value: string) {
    // A saved value that is not a preset shows as Custom and stays until another one is chosen.
    const preset = SENSITIVITY_PRESETS.find((item) => item === value);
    if (preset) onpreset(preset);
  }
</script>

<div class="tune" data-testid="ner-model-settings">
  <div class="rx-field">
    <label for="ner-sensitivity">Sensitivity</label>
    <select
      id="ner-sensitivity"
      value={current}
      {disabled}
      onchange={(e) => choosePreset(e.currentTarget.value)}
    >
      {#each SENSITIVITY_PRESETS as preset (preset)}
        <option value={preset}>{SENSITIVITY_LABELS[preset]}</option>
      {/each}
      {#if current === 'custom'}
        <option value="custom">{SENSITIVITY_LABELS.custom}</option>
      {/if}
    </select>
    <span class="rx-field-hint">Catch more finds more names, with more false alarms.</span>
  </div>

  <div class="rx-field">
    <label for="ner-memory">Memory</label>
    <select
      id="ner-memory"
      value={String(draft.concurrency)}
      {disabled}
      onchange={(e) => onconcurrency(Number(e.currentTarget.value))}
    >
      {#each MEMORY_CHOICES as choice (choice.value)}
        <option value={String(choice.value)}>{choice.label}</option>
      {/each}
    </select>
    <span class="rx-field-hint">Lower memory checks one text at a time. Good for small servers.</span>
  </div>

  <div class="remove">
    <Button variant="danger" size="sm" {disabled} onclick={onremove}>Remove model</Button>
  </div>
</div>

<style>
  .tune {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    flex-basis: 100%;
    gap: 0.75rem;
    padding: 0.75rem;
    border: 1px solid var(--rx-border);
    border-radius: 0.6rem;
    background: var(--rx-surface-muted);
    min-width: 0;
  }

  .tune select {
    width: 100%;
    min-width: 0;
    box-sizing: border-box;
  }

  .remove {
    grid-column: 1 / -1;
  }

  @media (max-width: 860px) {
    .tune {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
