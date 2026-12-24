<script lang="ts">
  import { formatCount, type DayColumn } from '../logic/findings';

  let { columns }: { columns: DayColumn[] } = $props();

  let peak = $derived(columns.reduce((m, c) => Math.max(m, c.split.total), 0));
</script>

<div class="daily">
  <div class="chart" role="img" aria-label="Findings per day. Busiest day: {formatCount(peak)}.">
    {#each columns as col (col.day)}
      <div class="col" title={col.summary}>
        <div class="stack" style:height="{col.heightPct}%">
          <i class="l" style:height="{col.segments.logOnly}%"></i>
          <i class="r" style:height="{col.segments.redacted}%"></i>
          <i class="b" style:height="{col.segments.blocked}%"></i>
        </div>
      </div>
    {/each}
  </div>
  <div class="axis rx-muted">
    <span>{columns[0]?.day ?? ''}</span>
    <span>Peak {formatCount(peak)} per day</span>
    <span>{columns[columns.length - 1]?.day ?? ''}</span>
  </div>
</div>

<style>
  .daily {
    display: grid;
    gap: 0.4rem;
    min-width: 0;
  }

  .chart {
    display: flex;
    align-items: flex-end;
    gap: 2px;
    height: 7rem;
    border-bottom: 1px solid var(--rx-border-strong);
    min-width: 0;
  }

  .col {
    flex: 1 1 0;
    min-width: 0;
    height: 100%;
    display: flex;
    align-items: flex-end;
  }

  .stack {
    width: 100%;
    display: flex;
    flex-direction: column-reverse;
    border-radius: 2px 2px 0 0;
    overflow: hidden;
    min-height: 0;
  }

  .stack i {
    display: block;
    width: 100%;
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

  .axis {
    display: flex;
    justify-content: space-between;
    gap: 0.5rem;
    font-size: 0.75rem;
    font-variant-numeric: tabular-nums;
  }
</style>
