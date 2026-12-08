<script lang="ts">
  import { onMount, tick } from 'svelte';
  import '../app.css';

  let { children } = $props();

  onMount(async () => {
    await tick();
    document.documentElement.dataset.routrixClientReady = 'true';
  });
</script>

{@render children()}
