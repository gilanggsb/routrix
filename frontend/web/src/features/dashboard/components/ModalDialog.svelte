<script module lang="ts">
  /** Open dialogs, oldest first. Only the last one answers Escape and Tab. */
  const openDialogs: symbol[] = [];

  const FOCUSABLE =
    'a[href], button:not([disabled]), input:not([disabled]), select:not([disabled]), textarea:not([disabled]), summary, [tabindex]:not([tabindex="-1"])';
</script>

<script lang="ts">
  import Button from './Button.svelte';
  import type { Snippet } from 'svelte';
  import { X } from '@lucide/svelte';

  interface Props {
    open: boolean;
    title: string;
    size?: 'md' | 'lg';
    /** `drawer` slides in from the right and keeps the focus inside. */
    placement?: 'center' | 'drawer';
    subtitle?: string;
    onclose: () => void;
    /** Block Esc, backdrop click, and the header X while true. Pass the same flag that disables the dialog's Cancel button. */
    closeDisabled?: boolean;
    children: Snippet;
  }

  let {
    open,
    title,
    size = 'md',
    placement = 'center',
    subtitle = '',
    onclose,
    closeDisabled = false,
    children
  }: Props = $props();

  const id = Symbol();
  let panel: HTMLDivElement | undefined = $state();
  /** The drawer, and a dialog on top of another one, trap the focus. */
  let trapped = false;

  $effect(() => {
    if (!open || !panel) return;
    const node = panel;
    const previous = document.activeElement as HTMLElement | null;
    trapped = placement === 'drawer' || openDialogs.length > 0;
    openDialogs.push(id);
    if (trapped && !node.contains(document.activeElement)) {
      const field = node.querySelector<HTMLElement>('.rx-modal-body input:not([disabled])');
      (field ?? node).focus();
    }
    return () => {
      openDialogs.splice(openDialogs.indexOf(id), 1);
      if (trapped && previous?.isConnected) previous.focus();
    };
  });

  function keepFocusInside(event: KeyboardEvent, node: HTMLElement) {
    const items = [...node.querySelectorAll<HTMLElement>(FOCUSABLE)].filter(
      (item) => item.getClientRects().length > 0
    );
    const first = items[0];
    const last = items[items.length - 1];
    const active = document.activeElement;
    const outside = !node.contains(active) || active === node;
    if (event.shiftKey && (outside || active === first)) {
      event.preventDefault();
      last?.focus();
    } else if (!event.shiftKey && (!node.contains(active) || active === last)) {
      event.preventDefault();
      first?.focus();
    }
  }

  function handleKeydown(event: KeyboardEvent) {
    if (!open || openDialogs.at(-1) !== id) return;
    if (event.key === 'Escape') {
      event.preventDefault();
      if (!closeDisabled) onclose();
    } else if (event.key === 'Tab' && trapped && panel) {
      keepFocusInside(event, panel);
    }
  }

  function handleBackdropClick(event: MouseEvent) {
    if (event.target === event.currentTarget && !closeDisabled) {
      onclose();
    }
  }
</script>

<svelte:window onkeydown={handleKeydown} />

{#if open}
  <div
    class="rx-modal-backdrop"
    class:drawer={placement === 'drawer'}
    role="presentation"
    onclick={handleBackdropClick}
  >
    <div
      bind:this={panel}
      class="rx-modal rx-card"
      class:lg={size === 'lg'}
      class:drawer={placement === 'drawer'}
      role="dialog"
      aria-modal="true"
      aria-label={title}
      tabindex="-1"
    >
      <div class="rx-modal-header">
        <div>
          <h2>{title}</h2>
          {#if subtitle}<span class="rx-field-hint">{subtitle}</span>{/if}
        </div>
        <Button
          unstyled
          type="button"
          class="rx-icon-btn"
          aria-label="Close modal"
          disabled={closeDisabled}
          onclick={onclose}
        >
          <X size={18} />
        </Button>
      </div>
      <div class="rx-modal-body">
        {@render children()}
      </div>
    </div>
  </div>
{/if}
