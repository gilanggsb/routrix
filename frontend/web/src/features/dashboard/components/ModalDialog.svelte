<script lang="ts">
  import Button from './Button.svelte';
  import type { Snippet } from 'svelte';
  import { X } from '@lucide/svelte';

  interface Props {
    open: boolean;
    title: string;
    size?: 'md' | 'lg';
    onclose: () => void;
    /** Block Esc, backdrop click, and the header X while true. Pass the same flag that disables the dialog's Cancel button. */
    closeDisabled?: boolean;
    children: Snippet;
  }

  let { open, title, size = 'md', onclose, closeDisabled = false, children }: Props = $props();

  function handleKeydown(event: KeyboardEvent) {
    if (open && event.key === 'Escape') {
      event.preventDefault();
      if (!closeDisabled) onclose();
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
  <div class="rx-modal-backdrop" role="presentation" onclick={handleBackdropClick}>
    <div
      class="rx-modal rx-card"
      class:lg={size === 'lg'}
      role="dialog"
      aria-modal="true"
      aria-label={title}
    >
      <div class="rx-modal-header">
        <h2>{title}</h2>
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
