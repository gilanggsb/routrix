<script lang="ts">
  import { tick } from 'svelte';
  import { X } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import PrivacyTestText from '../../settings/ui/PrivacyTestText.svelte';
  import type { CustomRuleDraft, PrivacyCustomRule } from '../../settings/logic/privacy-pure';
  import { TRY_IT_BUTTON_ID } from '../state/try-it-state.svelte';

  interface Props {
    open: boolean;
    /** Draft rules, so a rule can be tried before it is saved. */
    rules: PrivacyCustomRule[];
    onclose: () => void;
    onmakerule: (draft: CustomRuleDraft) => void;
  }

  let { open, rules, onclose, onmakerule }: Props = $props();

  let drawerEl: HTMLElement | undefined = $state();
  let wasOpen = false;

  const FOCUSABLE =
    'a[href], button:not([disabled]), textarea:not([disabled]), input:not([disabled]), select:not([disabled]), [tabindex]:not([tabindex="-1"])';

  // The drawer stays mounted while closed, so the text and the result are kept.
  $effect(() => {
    if (open === wasOpen) return;
    wasOpen = open;
    if (!open) {
      document.getElementById(TRY_IT_BUTTON_ID)?.focus();
      return;
    }
    const previous = document.body.style.overflow;
    document.body.style.overflow = 'hidden';
    void tick().then(() => document.getElementById('privacy-test-input')?.focus());
    return () => {
      document.body.style.overflow = previous;
    };
  });

  function handleKeydown(event: KeyboardEvent): void {
    if (!open) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      onclose();
      return;
    }
    if (event.key !== 'Tab' || !drawerEl) return;
    const items = Array.from(drawerEl.querySelectorAll<HTMLElement>(FOCUSABLE));
    if (items.length === 0) return;
    const first = items[0];
    const last = items[items.length - 1];
    const current = document.activeElement;
    if (event.shiftKey && (current === first || !drawerEl.contains(current))) {
      event.preventDefault();
      last.focus();
    } else if (!event.shiftKey && (current === last || !drawerEl.contains(current))) {
      event.preventDefault();
      first.focus();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

<div class="try-backdrop" hidden={!open} role="presentation" onclick={onclose}></div>
<div
  class="try-drawer"
  hidden={!open}
  role="dialog"
  aria-modal="true"
  aria-labelledby="privacy-try-title"
  bind:this={drawerEl}
>
  <div class="try-head">
    <div>
      <h2 id="privacy-try-title">Try it</h2>
      <p class="rx-muted">Uses your unsaved changes. The text is not stored or logged.</p>
    </div>
    <Button iconOnly icon={X} label="Close Try it" onclick={onclose} />
  </div>
  <div class="try-body">
    <PrivacyTestText {rules} {onmakerule} />
  </div>
</div>

<style>
  .try-backdrop {
    position: fixed;
    inset: 0;
    z-index: 70;
    background: rgba(2, 6, 12, 0.55);
  }

  .try-drawer {
    position: fixed;
    z-index: 71;
    top: 0;
    right: 0;
    bottom: 0;
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    width: min(30rem, 100vw);
    background: var(--rx-surface-solid);
    border-left: 1px solid var(--rx-border-strong);
    box-shadow: -1rem 0 3rem rgba(0, 0, 0, 0.4);
  }

  .try-backdrop[hidden],
  .try-drawer[hidden] {
    display: none;
  }

  .try-head {
    display: flex;
    justify-content: space-between;
    align-items: flex-start;
    gap: 0.5rem;
    padding: 1rem 1.25rem;
    border-bottom: 1px solid var(--rx-border);
  }

  .try-head h2 {
    margin: 0;
    font-size: 1.1rem;
  }

  .try-head p {
    margin: 0.2rem 0 0;
    font-size: 0.85rem;
  }

  .try-body {
    overflow: auto;
    padding: 1.25rem;
    min-width: 0;
  }

  @media (max-width: 640px) {
    .try-drawer {
      width: 100vw;
      border-left: 0;
    }
  }
</style>
