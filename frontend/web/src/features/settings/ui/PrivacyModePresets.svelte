<script lang="ts">
  import { MODE_PRESETS, modeBannerText, type PrivacyMode } from '../logic/privacy-pure';

  interface Props {
    mode: PrivacyMode;
    busy: boolean;
    onselect: (mode: PrivacyMode) => void;
    onrecommended: () => void;
  }

  let { mode, busy, onselect, onrecommended }: Props = $props();

  let banner = $derived(modeBannerText(mode));
</script>

<div class="presets-block">
  <div>
    <h3 class="presets-title">Mode preset</h3>
    <p class="rx-muted presets-hint">
      Pick a starting point. You can still change each category below. Changing the mode asks for
      confirmation.
    </p>
  </div>

  <div class="presets" role="group" aria-label="Firewall mode">
    {#each MODE_PRESETS as preset (preset.mode)}
      <button
        class="preset"
        type="button"
        disabled={busy}
        aria-pressed={mode === preset.mode}
        onclick={() => onselect(preset.mode)}
      >
        <b>{preset.label}</b>
        <span>{preset.hint}</span>
      </button>
    {/each}
    <button class="preset" type="button" disabled={busy} aria-pressed="false" onclick={onrecommended}>
      <b>Recommended</b>
      <span>Credentials block, secrets and PII redact, IP log only.</span>
    </button>
  </div>

  {#if banner}
    <div class="rx-banner privacy-warning" class:error={mode === 'block'} role="note">{banner}</div>
  {/if}
</div>

<style>
  .presets-block {
    display: grid;
    gap: 0.85rem;
    min-width: 0;
  }

  .presets-title {
    margin: 0 0 0.25rem;
    font-size: 0.95rem;
  }

  .presets-hint {
    margin: 0;
  }

  .presets {
    display: grid;
    grid-template-columns: repeat(5, minmax(0, 1fr));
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
    overflow-wrap: anywhere;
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
    overflow-wrap: anywhere;
  }

  @media (max-width: 900px) {
    .presets {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  @media (max-width: 420px) {
    .presets {
      grid-template-columns: minmax(0, 1fr);
    }
  }
</style>
