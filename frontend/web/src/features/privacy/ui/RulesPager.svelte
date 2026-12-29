<script lang="ts">
  import { ChevronLeft, ChevronRight } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';

  interface Props {
    page: number;
    pages: number;
    from: number;
    to: number;
    total: number;
    onpage: (page: number) => void;
  }

  let { page, pages, from, to, total, onpage }: Props = $props();

  /** Page numbers to show: first, last, and the current page with one neighbour each side. */
  let numbers = $derived.by(() => {
    const keep = new Set([1, pages, page - 1, page, page + 1].filter((n) => n >= 1 && n <= pages));
    const sorted = [...keep].sort((a, b) => a - b);
    const out: (number | 'gap')[] = [];
    for (const n of sorted) {
      const last = out[out.length - 1];
      if (typeof last === 'number' && n - last > 1) out.push('gap');
      out.push(n);
    }
    return out;
  });
</script>

<nav class="pager" aria-label="Rules pages">
  <span class="rx-muted" role="status">{from}–{to} of {total}</span>
  <div class="pages">
    <Button variant="secondary" size="sm" iconOnly icon={ChevronLeft} label="Previous page" disabled={page <= 1} onclick={() => onpage(page - 1)} />
    {#each numbers as n, i (n === 'gap' ? `gap-${i}` : n)}
      {#if n === 'gap'}
        <span class="gap rx-muted" aria-hidden="true">…</span>
      {:else}
        <Button
          variant={n === page ? 'primary' : 'secondary'}
          size="sm"
          aria-label={`Page ${n}`}
          aria-current={n === page ? 'page' : undefined}
          onclick={() => onpage(n)}
        >
          {n}
        </Button>
      {/if}
    {/each}
    <Button variant="secondary" size="sm" iconOnly icon={ChevronRight} label="Next page" disabled={page >= pages} onclick={() => onpage(page + 1)} />
  </div>
</nav>

<style>
  .pager {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
    justify-content: space-between;
  }
  .pages {
    display: flex;
    flex-wrap: wrap;
    gap: 0.35rem;
    align-items: center;
  }
  .gap {
    padding: 0 0.2rem;
  }
</style>
