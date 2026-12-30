<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { formatCount, type BarRow } from '../logic/findings';

  interface Props {
    rows: BarRow[];
    label: string;
    /** Stacked layout: name and value on one line, bar below. Used for long names. */
    stacked?: boolean;
    mono?: boolean;
    /** When set, each name is a button that calls this with the row key. */
    onpick?: (key: string) => void;
    pickLabel?: (row: BarRow) => string;
    /** Muted line shown when there are no rows. */
    empty?: string;
  }

  let { rows, label, stacked = false, mono = false, onpick, pickLabel, empty = 'No findings in this range.' }: Props = $props();
</script>

{#if rows.length === 0}
  <p class="none">{empty}</p>
{:else}
<ul class="bars" aria-label={label}>
  {#each rows as row (row.key)}
    <li class="bar-row" class:stacked>
      <span class="name" class:rx-mono={mono}>
        {#if onpick}
          <Button unstyled class="pick" aria-label={pickLabel?.(row)} onclick={() => onpick(row.key)}>
            {row.label}
          </Button>
        {:else}
          {row.label}
        {/if}
      </span>
      <div class="track" role="img" aria-label={row.summary}>
        <div class="fill" style:width="{row.widthPct}%">
          <i class="b" style:width="{row.segments.blocked}%"></i>
          <i class="r" style:width="{row.segments.redacted}%"></i>
          <i class="l" style:width="{row.segments.logOnly}%"></i>
        </div>
      </div>
      <span class="val">{formatCount(row.total)}</span>
    </li>
  {/each}
</ul>
{/if}

<style>
  .none {
    margin: 0;
    font-size: 0.85rem;
    color: var(--rx-text-muted);
  }

  .bars {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 0.65rem;
    min-width: 0;
  }

  .bar-row {
    display: grid;
    grid-template-columns: minmax(5rem, 11rem) minmax(0, 1fr) 3.5rem;
    gap: 0.65rem;
    align-items: center;
    font-size: 0.85rem;
    min-width: 0;
  }

  .bar-row.stacked {
    grid-template-columns: minmax(0, 1fr) 3.5rem;
    gap: 0.3rem 0.65rem;
  }

  .bar-row.stacked .track {
    grid-column: 1 / -1;
    grid-row: 2;
  }

  .name {
    color: var(--rx-text-soft);
    overflow-wrap: anywhere;
    line-height: 1.3;
    min-width: 0;
  }

  .val {
    text-align: right;
    font-variant-numeric: tabular-nums;
    color: #fff;
    font-weight: 700;
  }

  .track {
    height: 0.85rem;
    border-radius: 0.3rem;
    background: rgba(41, 65, 95, 0.45);
    overflow: hidden;
  }

  .fill {
    display: flex;
    gap: 2px;
    height: 100%;
    border-radius: 0 4px 4px 0;
    overflow: hidden;
  }

  .name :global(.pick) {
    min-height: 0;
    padding: 0;
    border: 0;
    background: none;
    color: var(--rx-accent);
    font: inherit;
    text-align: left;
    text-decoration: underline;
    cursor: pointer;
    overflow-wrap: anywhere;
  }

  .name :global(.pick:focus-visible) {
    outline: 2px solid var(--rx-accent);
    outline-offset: 2px;
  }

  .fill i {
    display: block;
    height: 100%;
  }

  .b {
    background: var(--viz-block);
  }

  .r {
    background: var(--viz-redact);
  }

  .l {
    background: var(--viz-log);
  }

  @media (max-width: 640px) {
    .bar-row {
      grid-template-columns: minmax(0, 1fr) 3.5rem;
      gap: 0.3rem 0.65rem;
    }

    .bar-row .track {
      grid-column: 1 / -1;
      grid-row: 2;
    }
  }
</style>
