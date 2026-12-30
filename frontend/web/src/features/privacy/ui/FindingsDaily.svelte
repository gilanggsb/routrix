<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import FindingsLegend from './FindingsLegend.svelte';
  import FindingsDailyTable from './FindingsDailyTable.svelte';
  import { formatCount, summarizeSplit, type DayRow } from '../logic/findings';
  import {
    ACTION_LABELS,
    buildDailyChart,
    CHART_WIDTH,
    formatDay,
    roundedTopPath
  } from '../logic/findings-chart';

  let { days }: { days: DayRow[] } = $props();

  // 1 viewBox unit = 1 px, so axis text keeps its CSS size at every width.
  let measured = $state(0);
  let chart = $derived(buildDailyChart(days, measured || CHART_WIDTH));
  let peak = $derived(days.reduce((m, d) => Math.max(m, d.split.total), 0));
  let asTable = $state(false);
  // Hovered or focused day. Null hides the tooltip.
  let shown = $state<number | null>(null);
  // The one day that is a tab stop. Arrow keys move it.
  let stop = $state(0);
  let wrap = $state<HTMLElement>();

  let tip = $derived(shown === null ? null : chart.bars[shown]);
  let tipLeft = $derived(
    tip ? Math.min(86, Math.max(14, ((tip.x + tip.width / 2) / chart.width) * 100)) : 0
  );

  function onKey(event: KeyboardEvent, index: number): void {
    const last = chart.bars.length - 1;
    const next =
      event.key === 'ArrowRight' ? Math.min(index + 1, last)
      : event.key === 'ArrowLeft' ? Math.max(index - 1, 0)
      : event.key === 'Home' ? 0
      : event.key === 'End' ? last
      : -1;
    if (next < 0) return;
    event.preventDefault();
    stop = next;
    wrap?.querySelectorAll<SVGElement>('.hit')[next]?.focus();
  }
</script>

<div class="daily">
  <div class="bar">
    <FindingsLegend />
    <Button
      variant="ghost"
      size="sm"
      class="toggle"
      aria-pressed={asTable}
      onclick={() => (asTable = !asTable)}
    >
      {asTable ? 'Show as chart' : 'Show as table'}
    </Button>
  </div>

  {#if asTable}
    <FindingsDailyTable {days} />
  {:else}
    <div class="wrap" bind:this={wrap} bind:clientWidth={measured}>
      <svg
        class="chart"
        width={chart.width}
        height={chart.height}
        viewBox="0 0 {chart.width} {chart.height}"
        role="group"
        aria-label="Findings per day by action. Busiest day: {formatCount(peak)}. Use the arrow keys to move between days."
      >
        {#each chart.ticks as t (t.value)}
          <line class="grid" class:base={t.value === 0} x1={chart.plot.left} x2={chart.plot.right} y1={t.y} y2={t.y} />
          <text x={chart.plot.left - 6} y={t.y + 4} text-anchor="end">{formatCount(t.value)}</text>
        {/each}
        {#each chart.bars as bar, i (bar.day)}
          <g class="col">
            {#each bar.segments as seg (seg.action)}
              {#if seg.top}
                <path class={seg.action} d={roundedTopPath(bar.x, seg.y, bar.width, seg.height)} />
              {:else}
                <rect class={seg.action} x={bar.x} y={seg.y} width={bar.width} height={seg.height} />
              {/if}
            {/each}
            <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
            <rect
              class="hit"
              role="img"
              tabindex={i === stop ? 0 : -1}
              aria-label={summarizeSplit(formatDay(bar.day), bar.split)}
              x={bar.slotX}
              y={chart.plot.top}
              width={bar.slotWidth}
              height={chart.plot.bottom - chart.plot.top}
              onmouseenter={() => (shown = i)}
              onmouseleave={() => (shown = null)}
              onfocus={() => {
                stop = i;
                shown = i;
              }}
              onblur={() => (shown = null)}
              onkeydown={(event) => onKey(event, i)}
            />
          </g>
        {/each}
        {#each chart.labels as label (label.x)}
          <text x={label.x} y={chart.height - 6} text-anchor="middle">{label.text}</text>
        {/each}
      </svg>
      {#if tip}
        <div class="tip" style:left="{tipLeft}%" aria-hidden="true">
          <b>{formatDay(tip.day)}</b>
          {#each ['blocked', 'redacted', 'logOnly'] as const as action (action)}
            <div>
              <span><i class="dot {action}"></i>{ACTION_LABELS[action]}</span>
              <span class="num">{formatCount(tip.split[action])}</span>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/if}
</div>

<style>
  .daily {
    display: grid;
    gap: 0.6rem;
    min-width: 0;
  }

  .bar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 0.5rem;
  }

  .bar :global(.toggle.rx-btn) {
    color: var(--rx-accent);
    font-weight: 700;
  }

  .wrap {
    position: relative;
    min-width: 0;
  }

  .chart {
    display: block;
    max-width: 100%;
    overflow: visible;
  }

  .chart text {
    fill: var(--rx-text-muted);
    font-size: 0.75rem;
    font-variant-numeric: tabular-nums;
  }

  .grid {
    stroke: rgba(82, 107, 136, 0.35);
    stroke-width: 1;
  }

  .grid.base {
    stroke: var(--rx-border-strong);
  }

  .logOnly {
    fill: var(--viz-log);
  }

  .redacted {
    fill: var(--viz-redact);
  }

  .blocked {
    fill: var(--viz-block);
  }

  .hit {
    fill: transparent;
    cursor: default;
  }

  .hit:focus {
    outline: none;
    fill: rgba(120, 212, 255, 0.1);
    stroke: var(--rx-accent);
    stroke-width: 1.5;
  }

  .hit:hover {
    fill: rgba(120, 212, 255, 0.07);
  }

  .tip {
    position: absolute;
    top: 0;
    transform: translateX(-50%);
    z-index: 6;
    pointer-events: none;
    min-width: 9rem;
    display: grid;
    gap: 0.2rem;
    padding: 0.45rem 0.6rem;
    border-radius: 0.45rem;
    border: 1px solid var(--rx-border-strong);
    background: var(--rx-surface-solid);
    box-shadow: 0 0.5rem 1.5rem rgba(0, 0, 0, 0.4);
    font-size: 0.78rem;
    color: var(--rx-text);
  }

  .tip b {
    color: #fff;
  }

  .tip div {
    display: flex;
    justify-content: space-between;
    gap: 0.75rem;
  }

  .tip span {
    display: inline-flex;
    align-items: center;
    gap: 0.4rem;
  }

  .num {
    font-variant-numeric: tabular-nums;
  }

  .dot {
    display: inline-block;
    width: 0.6rem;
    height: 0.6rem;
    border-radius: 50%;
  }

  .dot.logOnly {
    background: var(--viz-log);
  }

  .dot.redacted {
    background: var(--viz-redact);
  }

  .dot.blocked {
    background: var(--viz-block);
  }

  @media (prefers-reduced-motion: no-preference) {
    .tip {
      animation: tip-in 0.12s ease-out;
    }

    .col :global(path),
    .col :global(rect) {
      transition: opacity 0.12s;
    }
  }

  @keyframes tip-in {
    from {
      opacity: 0;
    }
  }
</style>
