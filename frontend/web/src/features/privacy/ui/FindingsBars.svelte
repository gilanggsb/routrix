<script lang="ts">
  import { formatCount, type BarRow } from '../logic/findings';

  interface Props {
    rows: BarRow[];
    label: string;
    /** Stacked layout: name and value on one line, bar below. Used for long names. */
    stacked?: boolean;
    mono?: boolean;
  }

  let { rows, label, stacked = false, mono = false }: Props = $props();
</script>

<ul class="bars" aria-label={label}>
  {#each rows as row (row.key)}
    <li class="bar-row" class:stacked>
      <span class="name" class:rx-mono={mono}>
        {row.label}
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

<style>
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
    height: 100%;
  }

  .fill i {
    display: block;
    height: 100%;
  }

  .b {
    background: var(--rx-danger);
  }

  .r {
    background: var(--rx-accent);
  }

  .l {
    background: var(--rx-slate-bar);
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
