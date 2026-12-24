<script lang="ts">
  import {
    MODE_PRESETS,
    modeBannerText,
    type PrivacyMode,
    type PrivacyPresetState
  } from '../logic/privacy-pure';
  import PrivacyModeBadge from './PrivacyModeBadge.svelte';
  import PrivacySection from './PrivacySection.svelte';

  interface Props {
    mode: PrivacyMode;
    /** Effective preset from the saved categories; decides the pressed card and the badge. */
    preset: PrivacyPresetState;
    busy: boolean;
    onselect: (mode: PrivacyMode) => void;
    onrecommended: () => void;
  }

  let { mode, preset, busy, onselect, onrecommended }: Props = $props();

  let banner = $derived(modeBannerText(mode));
</script>

{#if banner}
  <div class="rx-banner privacy-warning" class:error={mode === 'block'} role="note">{banner}</div>
{/if}

<PrivacySection
  id="privacy-mode-heading"
  title="Mode preset"
  hint="Pick a starting point. You can still change each category below. Changing the mode asks for confirmation."
>
  {#snippet aside()}
    <PrivacyModeBadge state={preset} />
  {/snippet}

  <div class="presets" role="group" aria-label="Firewall mode">
    {#each MODE_PRESETS as card (card.mode)}
      <button
        class="preset"
        type="button"
        disabled={busy}
        aria-pressed={preset === card.mode}
        onclick={() => onselect(card.mode)}
      >
        <b>{card.label}</b>
        <span>{card.hint}</span>
      </button>
    {/each}
    <button class="preset" type="button" disabled={busy} aria-pressed={preset === 'recommended'} onclick={onrecommended}>
      <b>Recommended</b>
      <span>Credentials block, secrets and PII redact, IP log only.</span>
    </button>
  </div>
</PrivacySection>

<style>
  .presets {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 10rem), 1fr));
    gap: 0.65rem;
  }

  .preset {
    display: grid;
    gap: 0.25rem;
    align-content: start;
    min-width: 0;
    min-height: 4.5rem;
    padding: 0.7rem 0.85rem;
    border: 1px solid var(--rx-border);
    border-radius: 0.55rem;
    background: var(--rx-surface-muted);
    color: var(--rx-text-soft);
    text-align: left;
    cursor: pointer;
  }

  .preset b {
    color: #fff;
    font-size: 0.92rem;
  }

  .preset span {
    font-size: 0.78rem;
    color: var(--rx-text-muted);
  }

  .preset[aria-pressed='true'] {
    border-color: var(--rx-accent);
    background: rgba(120, 212, 255, 0.12);
  }

  .preset[aria-pressed='true'] b {
    color: var(--rx-accent);
  }

  .preset:focus-visible {
    outline: 2px solid var(--rx-accent);
    outline-offset: 1px;
  }

  .preset:disabled {
    opacity: 0.55;
    cursor: wait;
  }

  .privacy-warning {
    margin: 0;
    overflow-wrap: break-word;
  }
</style>
