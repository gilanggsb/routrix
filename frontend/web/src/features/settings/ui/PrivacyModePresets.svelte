<script lang="ts">
  import type { Snippet } from 'svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import {
    MODE_PRESETS,
    modeBannerText,
    type PrivacyMode,
    type PrivacyPresetState
  } from '../logic/privacy-pure';
  import PrivacyModeBadge from './PrivacyModeBadge.svelte';
  import PrivacySection from './PrivacySection.svelte';

  interface Props {
    /** Saved mode. The Active marker follows it. */
    mode: PrivacyMode;
    /** Mode picked in the draft. The checked card follows it. */
    selected: PrivacyMode;
    /** Effective preset from the saved categories; decides the badge and the recommended link. */
    preset: PrivacyPresetState;
    busy: boolean;
    onselect: (mode: PrivacyMode) => void;
    onrecommended: () => void;
    /** The "If checking fails" row. */
    children?: Snippet;
  }

  let { mode, selected, preset, busy, onselect, onrecommended, children }: Props = $props();

  let banner = $derived(modeBannerText(mode));
  let group = $state<HTMLElement>();

  // Arrow keys move focus between the cards. Choosing needs Enter or Space.
  function onkeydown(event: KeyboardEvent) {
    const step =
      event.key === 'ArrowRight' || event.key === 'ArrowDown'
        ? 1
        : event.key === 'ArrowLeft' || event.key === 'ArrowUp'
          ? -1
          : 0;
    if (!step || !group) return;
    const cards = [...group.querySelectorAll<HTMLElement>('[role="radio"]')];
    const at = cards.indexOf(document.activeElement as HTMLElement);
    if (at < 0) return;
    event.preventDefault();
    cards[(at + step + cards.length) % cards.length].focus();
  }
</script>

{#if banner}
  <div class="rx-banner privacy-warning" class:error={mode === 'block'} role="note">{banner}</div>
{/if}

<PrivacySection
  id="privacy-mode-heading"
  title="Mode"
  hint="What Routrix does when it finds sensitive data in a request. Changing the mode asks for confirmation when you save."
>
  {#snippet aside()}
    <PrivacyModeBadge state={preset} />
  {/snippet}

  <!-- svelte-ignore a11y_interactive_supports_focus -->
  <div
    class="modes"
    role="radiogroup"
    aria-label="Firewall mode"
    bind:this={group}
    {onkeydown}
  >
    {#each MODE_PRESETS as card (card.mode)}
      <Button
        unstyled
        class="mode"
        role="radio"
        disabled={busy}
        aria-checked={selected === card.mode}
        tabindex={selected === card.mode ? 0 : -1}
        onclick={() => onselect(card.mode)}
      >
        <span class="name">
          <span class="radio" aria-hidden="true"></span>
          {card.label}
          {#if mode === card.mode}<span class="rx-badge active">Active</span>{/if}
        </span>
        <span class="sub">{card.hint}</span>
      </Button>
    {/each}
  </div>

  <div class="row">
    <span class="rx-field-hint">
      {mode === 'off'
        ? 'Category actions are kept but not used while Off.'
        : 'Each data type below can still use its own action.'}
    </span>
    {#if mode !== 'off' && preset !== 'recommended'}
      <Button unstyled class="linkbtn" disabled={busy} onclick={onrecommended}>
        Use recommended actions
      </Button>
    {:else if preset === 'recommended'}
      <span class="rx-badge ok">Recommended actions</span>
    {/if}
  </div>

  {@render children?.()}
</PrivacySection>

<style>
  .modes {
    display: grid;
    grid-template-columns: repeat(4, minmax(0, 1fr));
    gap: 0.6rem;
  }

  .modes :global(.mode) {
    display: grid;
    align-content: start;
    gap: 0.25rem;
    min-width: 0;
    min-height: 5.5rem;
    padding: 0.8rem 0.9rem;
    border: 1px solid var(--rx-border);
    border-radius: 0.6rem;
    background: var(--rx-surface-muted);
    color: var(--rx-text-soft);
    font: inherit;
    text-align: left;
    cursor: pointer;
    transition:
      border-color 150ms ease,
      background-color 150ms ease;
  }

  .modes :global(.mode:hover:not(:disabled)) {
    border-color: var(--rx-border-strong);
  }

  .modes :global(.mode[aria-checked='true']) {
    border-color: var(--rx-accent);
    background: rgba(120, 212, 255, 0.08);
  }

  .modes :global(.mode:focus-visible),
  .row :global(.linkbtn:focus-visible) {
    outline: 2px solid var(--rx-accent);
    outline-offset: 1px;
  }

  .modes :global(.mode:disabled) {
    opacity: 0.55;
    cursor: wait;
  }

  .modes :global(.name) {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem;
    align-items: center;
    font-weight: 800;
    color: #fff;
  }

  .modes :global(.sub) {
    font-size: 0.8rem;
    color: var(--rx-text-muted);
  }

  .modes :global(.radio) {
    flex: none;
    width: 0.9rem;
    height: 0.9rem;
    border: 2px solid var(--rx-border-strong);
    border-radius: 999px;
  }

  .modes :global(.mode[aria-checked='true'] .radio) {
    border-color: var(--rx-accent);
    background: radial-gradient(var(--rx-accent) 45%, transparent 50%);
  }

  .active {
    background: rgba(120, 212, 255, 0.14);
    color: var(--rx-accent);
  }

  .ok {
    background: var(--rx-success-bg);
    color: var(--rx-success);
  }

  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.25rem 0.75rem;
    align-items: center;
  }

  .row :global(.linkbtn) {
    min-height: 44px;
    padding: 0;
    border: 0;
    background: none;
    color: var(--rx-accent);
    font: inherit;
    font-weight: 700;
    text-decoration: underline;
    text-underline-offset: 3px;
    cursor: pointer;
  }

  .privacy-warning {
    margin: 0;
    overflow-wrap: break-word;
  }

  @media (max-width: 900px) {
    .modes {
      grid-template-columns: repeat(2, minmax(0, 1fr));
    }
  }

  @media (max-width: 560px) {
    .modes {
      grid-template-columns: 1fr;
    }

    .modes :global(.mode) {
      min-height: 0;
    }
  }
</style>
