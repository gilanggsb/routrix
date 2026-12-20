<script lang="ts">
  import { Info } from '@lucide/svelte';
  let { text }: { text: string } = $props();
  let open = $state(false);
  function keydown(event: KeyboardEvent) {
    if (event.key === 'Escape') open = false;
    if (event.key === 'Enter' || event.key === ' ') { event.preventDefault(); open = !open; }
  }
</script>

<span class="info-wrap">
  <button class="info-button" type="button" aria-label="More information" aria-expanded={open} onclick={() => (open = !open)} onkeydown={keydown}>
    <Info size={15} aria-hidden="true" />
  </button>
  {#if open}<span class="info-popover" role="status">{text}</span>{/if}
</span>
