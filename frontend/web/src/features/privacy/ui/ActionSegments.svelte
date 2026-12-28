<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import type { PrivacyAction } from '../../settings/logic/privacy-types';
  import { ACTION_LABELS } from '../logic/privacy-summary';

  interface Props {
    value: PrivacyAction;
    /** Id of the element that names the group. */
    labelId: string;
    disabled?: boolean;
    onchange: (action: PrivacyAction) => void;
  }

  let { value, labelId, disabled = false, onchange }: Props = $props();

  const CHOICES: readonly PrivacyAction[] = ['log_only', 'redact', 'block'];
  let group = $state<HTMLElement>();

  // Arrow keys move the choice and the focus, like a native radio group.
  function onkeydown(event: KeyboardEvent) {
    const step =
      event.key === 'ArrowRight' || event.key === 'ArrowDown'
        ? 1
        : event.key === 'ArrowLeft' || event.key === 'ArrowUp'
          ? -1
          : 0;
    if (!step || !group || disabled) return;
    event.preventDefault();
    const at = CHOICES.indexOf(value);
    const next = CHOICES[(at + step + CHOICES.length) % CHOICES.length];
    onchange(next);
    group.querySelector<HTMLElement>(`[data-v="${next}"]`)?.focus();
  }
</script>

<!-- svelte-ignore a11y_interactive_supports_focus -->
<div class="seg" role="radiogroup" aria-labelledby={labelId} bind:this={group} {onkeydown}>
  {#each CHOICES as choice (choice)}
    <Button
      unstyled
      class="seg-btn"
      role="radio"
      data-v={choice}
      aria-checked={value === choice}
      tabindex={value === choice ? 0 : -1}
      {disabled}
      onclick={() => onchange(choice)}
    >
      {ACTION_LABELS[choice]}
    </Button>
  {/each}
</div>

<style>
  .seg {
    display: inline-grid;
    grid-auto-flow: column;
    grid-auto-columns: 5.6rem;
    border: 1px solid var(--rx-border-strong);
    border-radius: 0.5rem;
    overflow: hidden;
    background: var(--rx-input-bg);
  }

  .seg :global(.seg-btn) {
    min-height: 2.75rem;
    border: 0;
    border-left: 1px solid var(--rx-border);
    background: none;
    color: var(--rx-text-soft);
    font: inherit;
    font-size: 0.8rem;
    font-weight: 700;
    cursor: pointer;
    transition:
      background-color 120ms ease,
      color 120ms ease;
  }

  .seg :global(.seg-btn:first-child) {
    border-left: 0;
  }

  .seg :global(.seg-btn:hover:not(:disabled)) {
    background: rgba(120, 212, 255, 0.08);
  }

  .seg :global(.seg-btn:focus-visible) {
    outline: 2px solid var(--rx-accent);
    outline-offset: -2px;
  }

  .seg :global(.seg-btn[aria-checked='true']) {
    background: rgba(120, 212, 255, 0.16);
    color: #fff;
    box-shadow: inset 0 -2px 0 var(--rx-accent);
  }

  .seg :global(.seg-btn[aria-checked='true'][data-v='block']) {
    background: var(--rx-danger-bg);
    box-shadow: inset 0 -2px 0 var(--rx-danger);
  }

  .seg :global(.seg-btn[aria-checked='true'][data-v='log_only']) {
    background: rgba(124, 232, 180, 0.12);
    box-shadow: inset 0 -2px 0 var(--rx-success);
  }

  .seg :global(.seg-btn:disabled) {
    cursor: not-allowed;
    opacity: 0.5;
  }

  @media (max-width: 560px) {
    .seg {
      grid-auto-columns: 1fr;
      width: 100%;
    }
  }
</style>
