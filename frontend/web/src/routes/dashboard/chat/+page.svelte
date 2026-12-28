<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { APP_ROUTES } from '../../../lib/routes';

  // Old URL: keep bookmarks working.
  onMount(() => {
    void goto(APP_ROUTES.playground + window.location.search + window.location.hash, {
      replaceState: true
    });
  });
</script>

<svelte:head>
  <title>Playground | Routrix</title>
</svelte:head>
