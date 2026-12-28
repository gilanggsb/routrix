<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import type { UsageStatsResponse } from '../../../lib/api-client';
  import {
    buildAreaChartGeometry,
    dailyUsage,
    formatEstimatedUsd,
    formatMetricAxisValue,
    type AreaChartPoint,
    type DailyMetric
  } from '../logic/daily-usage';

  let {
    stats,
    loading,
    period = 'all'
  }: {
    stats: UsageStatsResponse | null;
    loading: boolean;
    period?: string;
  } = $props();

  const METRIC_TABS: ReadonlyArray<{ key: DailyMetric; label: string }> = [
    { key: 'tokens', label: 'Tokens' },
    { key: 'requests', label: 'Requests' },
    { key: 'cost', label: 'Cost' }
  ];

  const CHART_WIDTH = 1040;
  const CHART_HEIGHT = 175;

  let metric = $state<DailyMetric>('tokens');
  let hoveredIndex = $state<number | null>(null);

  let days = $derived(dailyUsage(stats?.daily));
  let geometry = $derived(buildAreaChartGeometry(days, metric, CHART_WIDTH, CHART_HEIGHT));

  let xAxisLabels = $derived.by(() => {
    const pts = geometry.points;
    if (pts.length === 0) return [];
    const maxLabels = 12;
    if (pts.length <= maxLabels) {
      return pts.map((pt, index) => ({ pt, index }));
    }
    const step = Math.ceil((pts.length - 1) / (maxLabels - 1));
    const selected: Array<{ pt: AreaChartPoint; index: number }> = [];
    for (let i = 0; i < pts.length; i += step) {
      selected.push({ pt: pts[i], index: i });
    }
    const lastIdx = pts.length - 1;
    if (selected[selected.length - 1]?.index !== lastIdx) {
      selected.push({ pt: pts[lastIdx], index: lastIdx });
    }
    return selected;
  });

  let activePoint = $derived(
    hoveredIndex !== null && hoveredIndex >= 0 && hoveredIndex < geometry.points.length
      ? geometry.points[hoveredIndex]
      : null
  );

  function formatShortDate(dateKey: string): string {
    return dateKey.length === 10 && dateKey[4] === '-' ? dateKey.slice(5) : dateKey;
  }

  function handleChartPointerMove(event: PointerEvent) {
    const pts = geometry.points;
    if (pts.length === 0) return;
    const svg = event.currentTarget as SVGSVGElement;
    const rect = svg.getBoundingClientRect();
    if (rect.width <= 0) return;
    const svgX = ((event.clientX - rect.left) / rect.width) * CHART_WIDTH;
    let bestIdx = 0;
    let bestDist = Infinity;
    for (let i = 0; i < pts.length; i++) {
      const dist = Math.abs(pts[i].x - svgX);
      if (dist < bestDist) {
        bestDist = dist;
        bestIdx = i;
      }
    }
    hoveredIndex = bestIdx;
  }
</script>

<section class="rx-card daily-usage-card" aria-labelledby="daily-usage-heading">
  <div class="daily-chart-header">
    <h2 id="daily-usage-heading" class="sr-only">Daily Usage</h2>
    <div class="usage-segmented" role="tablist" aria-label="Daily usage metric">
      {#each METRIC_TABS as tab}
        <Button
          unstyled
          type="button"
          role="tab"
          class={`usage-seg-btn${metric === tab.key ? ' active' : ''}`}
          aria-selected={metric === tab.key}
          onclick={() => (metric = tab.key)}
        >
          {tab.label}
        </Button>
      {/each}
    </div>
    {#if activePoint}
      <div class="daily-hover-summary" aria-live="polite">
        <span class="rx-mono">{activePoint.dateKey}</span>
        <span>{formatMetricAxisValue(activePoint.value, metric)}</span>
      </div>
    {/if}
  </div>

  {#if loading}
    <p class="rx-muted">Loading daily usage…</p>
  {:else if !stats}
    <p class="rx-muted">Daily usage is unavailable.</p>
  {:else if days.length === 0}
    <p class="rx-muted" data-period={period}>No daily usage recorded yet.</p>
  {:else}
    <div class="daily-area-chart-wrap">
      <svg
        class="daily-area-chart"
        viewBox={`0 0 ${CHART_WIDTH} ${CHART_HEIGHT}`}
        preserveAspectRatio="xMinYMid meet"
        role="img"
        aria-label="Daily usage chart"
        data-metric={metric}
        onpointermove={handleChartPointerMove}
        onmouseleave={() => (hoveredIndex = null)}
      >
        <defs>
          <linearGradient id="usage-daily-area-fill" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stop-color="var(--rx-accent, #78d4ff)" stop-opacity="0.34" />
            <stop offset="100%" stop-color="var(--rx-accent, #78d4ff)" stop-opacity="0.02" />
          </linearGradient>
        </defs>

        {#each geometry.yTicks as tick}
          <line
            class="daily-grid-line"
            x1={geometry.plotLeft}
            x2={geometry.plotRight}
            y1={tick.y}
            y2={tick.y}
          />
          <text
            class="daily-axis-label y"
            x={geometry.plotLeft - 10}
            y={tick.y + 4}
            text-anchor="end"
          >
            {tick.label}
          </text>
        {/each}

        {#each xAxisLabels as { pt }}
          <line
            class="daily-grid-line vertical"
            x1={pt.x}
            x2={pt.x}
            y1={geometry.plotTop}
            y2={geometry.plotBottom}
          />
          <text
            class="daily-axis-label x"
            x={pt.x}
            y={geometry.plotBottom + 18}
            text-anchor="middle"
          >
            {formatShortDate(pt.dateKey)}
          </text>
        {/each}

        {#if geometry.areaPath}
          <path class="daily-area-path" d={geometry.areaPath} fill="url(#usage-daily-area-fill)" />
        {/if}

        {#if geometry.linePath && geometry.points.length >= 2}
          <path class="daily-line-path" d={geometry.linePath} />
        {/if}

        {#if activePoint}
          <line
            class="daily-crosshair"
            x1={activePoint.x}
            x2={activePoint.x}
            y1={geometry.plotTop}
            y2={geometry.plotBottom}
          />
        {/if}

        {#each geometry.points as pt, idx}
          <circle
            class="daily-point-dot"
            class:visible={geometry.points.length === 1 || hoveredIndex === idx}
            cx={pt.x}
            cy={pt.y}
            r={hoveredIndex === idx ? 4.5 : 3.5}
            data-date={pt.dateKey}
            data-value={pt.value}
          />
        {/each}
      </svg>

      {#if activePoint}
        <div
          class="daily-chart-tooltip"
          style:left="{Math.min(82, Math.max(12, (activePoint.x / CHART_WIDTH) * 100))}%"
          role="status"
        >
          <div class="daily-tooltip-date rx-mono">{activePoint.dateKey}</div>
          <div class="daily-tooltip-row">
            <span>Tokens</span>
            <strong>{activePoint.tokens !== null ? activePoint.tokens.toLocaleString('en-US') : '—'}</strong>
          </div>
          <div class="daily-tooltip-row">
            <span>Requests</span>
            <strong>{activePoint.requests !== null ? activePoint.requests.toLocaleString('en-US') : '—'}</strong>
          </div>
          <div class="daily-tooltip-row">
            <span>Cost</span>
            <strong>{formatEstimatedUsd(activePoint.cost)}</strong>
          </div>
        </div>
      {/if}
    </div>
    {#if period === 'today' || period === '24h'}
      <p class="daily-utc-note rx-muted">Daily buckets aggregate UTC dates and include partial UTC days.</p>
    {/if}
  {/if}
</section>
