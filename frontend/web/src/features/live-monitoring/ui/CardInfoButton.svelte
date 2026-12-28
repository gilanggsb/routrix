<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { Info } from '@lucide/svelte';

  let { text }: { text: string } = $props();
  let open = $state(false);
  let wrapEl: HTMLSpanElement | undefined = $state();

  function keydown(event: KeyboardEvent) {
    if (event.key === 'Escape') open = false;
    if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      open = !open;
    }
  }

  $effect(() => {
    if (!open) return;
    function handleOutside(event: MouseEvent) {
      if (wrapEl && !wrapEl.contains(event.target as Node)) open = false;
    }
    window.addEventListener('click', handleOutside);
    return () => window.removeEventListener('click', handleOutside);
  });
</script>

<span class="info-wrap" class:is-open={open} bind:this={wrapEl}>
  <Button
    unstyled
    class="info-button"
    type="button"
    aria-label="More information"
    aria-expanded={open}
    onclick={() => (open = !open)}
    onkeydown={keydown}
  >
    <Info size={15} aria-hidden="true" />
  </Button>
  {#if open}
    <span class="info-popover" role="status">{text}</span>
  {/if}
</span>
