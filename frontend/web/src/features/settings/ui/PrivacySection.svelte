<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    /** Id of the heading. The section is named by it. */
    id: string;
    title: string;
    hint?: string;
    /** Content at the right of the heading, such as a badge or buttons. */
    aside?: Snippet;
    children: Snippet;
  }

  let { id, title, hint = '', aside, children }: Props = $props();
</script>

<section class="rx-card privacy-section" aria-labelledby={id}>
  <header class="privacy-section-head">
    <div class="privacy-section-title">
      <h2 {id}>{title}</h2>
      {#if hint}
        <p class="rx-muted">{hint}</p>
      {/if}
    </div>
    {#if aside}
      <div class="privacy-section-aside">{@render aside()}</div>
    {/if}
  </header>
  {@render children()}
</section>

<style>
  .privacy-section {
    display: grid;
    gap: 1rem;
    min-width: 0;
    align-content: start;
  }

  .privacy-section-head {
    display: flex;
    flex-wrap: wrap;
    gap: 0.75rem 1rem;
    align-items: flex-start;
    justify-content: space-between;
  }

  .privacy-section-title {
    flex: 1 1 18rem;
    min-width: 0;
  }

  .privacy-section-title h2 {
    margin: 0;
    font-size: 1.1rem;
  }

  .privacy-section-title p {
    margin: 0.25rem 0 0;
  }

  .privacy-section-aside {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: center;
  }
</style>
