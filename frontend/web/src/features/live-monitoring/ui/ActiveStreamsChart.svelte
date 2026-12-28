<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import type { MonitoringRequest, MonitoringSnapshot } from '../logic/types.ts';
  import {
    applyBucketGaps,
    formatAxisTicks,
    formatClockTime,
    formatDuration,
    steppedAreaPathsWithGaps,
    steppedPathWithGaps,
    windowBucketCount,
    windowLabel
  } from '../logic/monitoring-pure.ts';
  import CardInfoButton from './CardInfoButton.svelte';

  let {
    snapshot,
    onInspect
  }: {
    snapshot: MonitoringSnapshot | null;
    onInspect?: (requestId: number | null) => void;
  } = $props();

  const SVG_W = 760;
  const SVG_H = 256;
  const PAD_LEFT = 36;
  const PAD_RIGHT = 14;
  const PAD_TOP = 18;
  const PAD_BOTTOM = 30;
  const PLOT_W = SVG_W - PAD_LEFT - PAD_RIGHT;
  const PLOT_H = SVG_H - PAD_TOP - PAD_BOTTOM;
  const BASELINE_Y = SVG_H - PAD_BOTTOM;
  const MODEL_COLORS = ['#78d4ff', '#c49bff', '#7ce8b4', '#f6c86b', '#5eead4', '#ff8f9c'];

  let windowSize = $state(1);
  let hiddenModels = $state<Record<string, boolean>>({});
  let hoveredIndex = $state<number | null>(null);
  let pinnedIndex = $state<number | null>(null);
  let pinnedTimeMs = $state<number | null>(null);
  let pinnedCounts = $state<Array<{ model: string; count: number | null; colorIndex: number }>>([]);
  let pinnedGap = $state(false);
  let pinnedX = $state<number | null>(null);
  let pinnedRequestId = $state<number | null>(null);

  const bucketCount = $derived(windowBucketCount(windowSize));
  const endMs = $derived(snapshot?.serverTimeMs ?? Date.now());
  const windowGaps = $derived((snapshot?.bucketGaps ?? []).slice(-bucketCount));
  const rawSeries = $derived.by(() => {
    const perModel = snapshot?.modelBuckets ?? [];
    if (perModel.length > 0) {
      return perModel.slice(0, 6).map((item, colorIndex) => ({
        model: item.model,
        colorIndex,
        counts: applyBucketGaps(item.counts.slice(-bucketCount), windowGaps)
      }));
    }
    const fallback = (snapshot?.windowBuckets ?? []).slice(-bucketCount);
    return fallback.length > 0
      ? [{ model: 'Active streams', colorIndex: 0, counts: applyBucketGaps(fallback, windowGaps) }]
      : [];
  });

  const visibleSeries = $derived(rawSeries.filter((item) => !hiddenModels[item.model]));
  const sampleCount = $derived(
    visibleSeries.reduce((max, item) => Math.max(max, item.counts.length), rawSeries[0]?.counts.length ?? 0)
  );
  const maxY = $derived.by(() => {
    let peak = 2;
    for (const item of visibleSeries) {
      for (const value of item.counts) {
        if (value !== null) peak = Math.max(peak, value);
      }
    }
    return Math.ceil(peak);
  });

  const yTicks = $derived.by(() => {
    const steps = maxY <= 4 ? maxY : 4;
    return Array.from({ length: steps + 1 }, (_, i) => {
      const value = Math.round((maxY * i) / steps);
      return { value, y: BASELINE_Y - (value / maxY) * PLOT_H };
    });
  });

  const xTicks = $derived(formatAxisTicks(endMs, windowSize, 5, PAD_LEFT, PLOT_W));

  function pointX(idx: number): number {
    return sampleCount <= 1 ? PAD_LEFT : PAD_LEFT + (idx / (sampleCount - 1)) * PLOT_W;
  }

  function pointY(value: number): number {
    return BASELINE_Y - (Math.min(maxY, Math.max(0, value)) / maxY) * PLOT_H;
  }

  function seriesPoints(counts: Array<number | null>) {
    return counts.map((value, idx) =>
      value !== null && Number.isFinite(value) ? { x: pointX(idx), y: pointY(value) } : null
    );
  }

  function seriesLines(counts: Array<number | null>): string[] {
    return steppedPathWithGaps(seriesPoints(counts));
  }

  function seriesAreas(counts: Array<number | null>): string[] {
    return steppedAreaPathsWithGaps(seriesPoints(counts), BASELINE_Y);
  }

  function isGapAt(idx: number): boolean {
    if (windowGaps.length === 0) return false;
    const offset = windowGaps.length - sampleCount;
    const gapIdx = idx + offset;
    return gapIdx >= 0 && Boolean(windowGaps[gapIdx]);
  }

  function sampleEpoch(idx: number): number {
    const spanMs = windowSize * 60_000;
    const ratio = sampleCount <= 1 ? 1 : idx / (sampleCount - 1);
    return Math.max(0, endMs - (1 - ratio) * spanMs);
  }

  function sampleSnapshotAt(idx: number) {
    const gap = isGapAt(idx);
    return visibleSeries.map((item) => ({
      model: item.model,
      colorIndex: item.colorIndex,
      count: gap ? null : (item.counts[idx] ?? 0)
    }));
  }

  function toggleModel(model: string) {
    hiddenModels = { ...hiddenModels, [model]: !hiddenModels[model] };
  }

  function pinSample(idx: number) {
    if (isGapAt(idx)) return;
    pinnedIndex = idx;
    pinnedTimeMs = sampleEpoch(idx);
    pinnedCounts = sampleSnapshotAt(idx);
    pinnedGap = false;
    pinnedX = pointX(idx);
    pinnedRequestId = snapshot?.activeRequests[0]?.id ?? null;
    hoveredIndex = idx;
  }

  function clearPinned() {
    pinnedIndex = null;
    pinnedTimeMs = null;
    pinnedCounts = [];
    pinnedGap = false;
    pinnedX = null;
    pinnedRequestId = null;
    hoveredIndex = null;
  }

  const activeData = $derived.by(() => {
    if (pinnedIndex !== null && pinnedTimeMs !== null && pinnedX !== null) {
      return {
        isPinned: true,
        isGap: pinnedGap,
        timeMs: pinnedTimeMs,
        x: pinnedX,
        rows: pinnedCounts,
        total: pinnedCounts.reduce((sum, row) => sum + (row.count ?? 0), 0)
      };
    }
    if (hoveredIndex !== null && hoveredIndex < sampleCount) {
      const gap = isGapAt(hoveredIndex);
      if (gap) return null;
      const rows = sampleSnapshotAt(hoveredIndex);
      return {
        isPinned: false,
        isGap: false,
        timeMs: sampleEpoch(hoveredIndex),
        x: pointX(hoveredIndex),
        rows,
        total: rows.reduce((sum, row) => sum + (row.count ?? 0), 0)
      };
    }
    return null;
  });

  function requestsForModel(model: string): MonitoringRequest[] {
    const active = snapshot?.activeRequests ?? [];
    if (model === 'Active streams') return active.slice(0, 4);
    if (model === 'other') {
      const named = rawSeries.map((item) => item.model).filter((name) => name !== 'other');
      return active.filter((req) => !named.some((name) => matchesSeries(req.model, name))).slice(0, 4);
    }
    return active.filter((req) => matchesSeries(req.model, model)).slice(0, 4);
  }

  // Series keys hold the upstream model; request rows may carry a "provider/" prefix.
  function matchesSeries(requestModel: string | null | undefined, seriesModel: string): boolean {
    if (!requestModel) return false;
    return requestModel === seriesModel || requestModel.endsWith(`/${seriesModel}`);
  }

  $effect(() => {
    const currentIds = new Set((snapshot?.activeRequests ?? []).map((request) => request.id));
    if (pinnedRequestId !== null && !currentIds.has(pinnedRequestId)) clearPinned();
    if (pinnedIndex !== null && pinnedIndex >= sampleCount) clearPinned();
  });

  $effect(() => {
    function handleKeydown(event: KeyboardEvent) {
      if (event.key === 'Escape' && pinnedIndex !== null) clearPinned();
    }
    window.addEventListener('keydown', handleKeydown);
    return () => window.removeEventListener('keydown', handleKeydown);
  });
</script>

<div class="section-heading">
  <div>
    <h2>Active streams <span class="count-badge">{snapshot?.metrics.activeStreams ?? 0}</span></h2>
    <p>Tracked in-flight requests by model over time</p>
  </div>
  <span class="time-label">{windowLabel(windowSize)}</span>
</div>

<div class="window-toolbar">
  <div class="window-group" role="group" aria-label="Time window">
    <span>Window</span>
    {#each [1, 5, 15] as size}
      <Button
        unstyled
        class={`window-btn${windowSize === size ? ' chosen' : ''}`}
        type="button"
        aria-pressed={windowSize === size}
        onclick={() => { windowSize = size; clearPinned(); }}
      >
        {size}m
      </Button>
    {/each}
  </div>
</div>

<section class="monitor-card stream-chart-card chart-card has-info">
  <header class="card-head">
    <div class="card-head-title">
      <h3>Stream concurrency</h3>
      <span class="card-head-meta">Discrete in-flight counts</span>
    </div>
    <CardInfoButton text="Stepped lines show active streams by model over the selected window. Hover to preview in the floating tooltip, or click a point to pin model details." />
  </header>

  <div class="chart-readout" role="status" aria-live="polite">
    {#if activeData}
      <span class="readout-time">{formatClockTime(activeData.timeMs, true)}</span>
      <span class="readout-total">Total {activeData.total}</span>
      {#if activeData.isPinned}
        <span class="readout-pinned-badge">Pinned</span>
      {/if}
      {#each activeData.rows as row}
        <span class="readout-series">
          <i class={`legend-swatch model-${row.colorIndex}`} aria-hidden="true"></i>
          {row.model}: <strong>{row.count}</strong>
        </span>
      {/each}
      {#if activeData.isPinned}
        <span class="readout-actions">
          <Button unstyled class="text-button" type="button" onclick={() => onInspect?.(pinnedRequestId)}>Inspect</Button>
          <Button unstyled class="filter-reset-btn" type="button" onclick={clearPinned}>Clear</Button>
        </span>
      {/if}
    {:else}
      <span class="readout-muted">Hover, focus, or click a point to inspect per-model details.</span>
    {/if}
  </div>

  <div class="streams-chart-wrap">
    <svg class="streams-chart stream-chart" viewBox={`0 0 ${SVG_W} ${SVG_H}`} role="img" aria-label="Active stream count by model over time">
      <defs>
        {#each MODEL_COLORS as color, idx}
          <linearGradient id={`stream-grad-${idx}`} x1="0" x2="0" y1="0" y2="1">
            <stop offset="0%" stop-color={color} stop-opacity="0.22" />
            <stop offset="100%" stop-color={color} stop-opacity="0" />
          </linearGradient>
        {/each}
      </defs>

      {#each yTicks as tick}
        <line x1={PAD_LEFT} x2={SVG_W - PAD_RIGHT} y1={tick.y} y2={tick.y} class="grid-line" class:baseline={tick.value === 0} />
        <text class="stream-axis-text" x={PAD_LEFT - 8} y={tick.y + 4} text-anchor="end">{tick.value}</text>
      {/each}

      {#each visibleSeries as item}
        {#each seriesAreas(item.counts) as area}
          <path d={area} fill={`url(#stream-grad-${item.colorIndex})`} />
        {/each}
        {#each seriesLines(item.counts) as line}
          <path d={line} class={`stream-line model-${item.colorIndex}`} />
        {/each}
      {/each}

      {#if activeData}
        <line class="crosshair-line" x1={activeData.x} x2={activeData.x} y1={PAD_TOP} y2={BASELINE_Y} />
        {#each activeData.rows as row}
          {#if row.count !== null}
            <circle class={`active-dot model-${row.colorIndex}`} cx={activeData.x} cy={pointY(row.count)} r="4" />
            {#if activeData.isPinned}
              <circle class="pinned-dot-ring" cx={activeData.x} cy={pointY(row.count)} r="7" />
            {/if}
          {/if}
        {/each}
      {/if}

      {#each xTicks as tick, idx}
        <text
          class="stream-axis-text"
          x={tick.x}
          y={SVG_H - 8}
          text-anchor={idx === 0 ? 'start' : idx === xTicks.length - 1 ? 'end' : 'middle'}
        >
          {tick.label}
        </text>
      {/each}

      {#each Array.from({ length: sampleCount }, (_, idx) => idx) as idx}
        {@const gap = isGapAt(idx)}
        {@const cx = pointX(idx)}
        {@const hitW = sampleCount <= 1 ? PLOT_W : Math.max(10, PLOT_W / sampleCount)}
        {@const firstVal = visibleSeries[0]?.counts[idx] ?? 0}
        {@const firstY = pointY(firstVal === null ? 0 : firstVal)}
        {#if !gap}
          <rect
            x={Math.max(PAD_LEFT, cx - hitW / 2)}
            y={PAD_TOP}
            width={hitW}
            height={PLOT_H}
            class="chart-point"
            tabindex="0"
            role="button"
            aria-label={`${formatClockTime(sampleEpoch(idx), true)}: ${sampleSnapshotAt(idx).reduce((s, r) => s + (r.count ?? 0), 0)} active streams`}
            onmouseenter={() => { if (pinnedIndex === null) hoveredIndex = idx; }}
            onmouseleave={() => { if (pinnedIndex === null) hoveredIndex = null; }}
            onfocus={() => { if (pinnedIndex === null) hoveredIndex = idx; }}
            onblur={() => { if (pinnedIndex === null) hoveredIndex = null; }}
            onclick={() => pinSample(idx)}
            onkeydown={(event) => {
              if (event.key === 'Enter' || event.key === ' ') {
                event.preventDefault();
                pinSample(idx);
              }
            }}
          />
          <circle cx={cx} cy={firstY} r="0" aria-hidden="true" />
        {/if}
      {/each}

      {#if activeData}
        {@const tipW = 164}
        {@const tipH = 38 + Math.max(1, activeData.rows.length) * 15}
        {@const tipX = activeData.x + 12 + tipW > SVG_W - PAD_RIGHT ? activeData.x - tipW - 12 : activeData.x + 12}
        {@const tipY = PAD_TOP + 6}
        <g class="chart-tooltip" transform={`translate(${Math.max(PAD_LEFT, tipX)} ${tipY})`}>
          <rect width={tipW} height={tipH} rx="6" />
          <text class="float-tip-title" x="10" y="16">{formatClockTime(activeData.timeMs, true)}</text>
          <text class="float-tip-total" x={tipW - 10} y="16" text-anchor="end">Total {activeData.total}</text>
          {#each activeData.rows as row, idx}
            <text class="float-tip-row" x="10" y={34 + idx * 15}>
              {row.model.slice(0, 18)}: {row.count}
            </text>
          {/each}
        </g>
      {/if}
    </svg>

    {#if rawSeries.length > 0}
      <div class="model-legend" role="group" aria-label="Model visibility">
        {#each rawSeries as item}
          <Button
            unstyled
            type="button"
            class="legend-toggle"
            aria-pressed={!hiddenModels[item.model]}
            onclick={() => toggleModel(item.model)}
          >
            <i class={`legend-swatch model-${item.colorIndex}`} aria-hidden="true"></i>
            <span>{item.model}</span>
          </Button>
        {/each}
      </div>
    {/if}

    {#if activeData?.isPinned}
      <div class="chart-selection-detail" aria-live="polite">
        <div class="chart-detail-head">
          <div class="chart-detail-title">
            <span class="readout-pinned-badge">Pinned stream snapshot</span>
            <strong>{formatClockTime(activeData.timeMs, true)}</strong>
            <span>{activeData.total} active</span>
          </div>
          <div class="readout-actions">
            <Button unstyled type="button" class="text-button" onclick={() => onInspect?.(pinnedRequestId)}>Inspect</Button>
            <Button unstyled type="button" class="filter-reset-btn" onclick={clearPinned}>Clear</Button>
          </div>
        </div>
        <div class="chart-detail-grid">
          {#each activeData.rows as row}
            {@const reqs = requestsForModel(row.model)}
            <div class="chart-model-card">
              <div class="chart-model-head">
                <span class="chart-model-name">
                  <i class={`legend-swatch model-${row.colorIndex}`} aria-hidden="true"></i>
                  <strong>{row.model}</strong>
                </span>
                <span class="chart-model-count">{row.count}</span>
              </div>
              {#if reqs.length > 0}
                <ul class="chart-req-list">
                  {#each reqs as req (req.id)}
                    <li class="chart-req-item">
                      <span class="chart-req-info">
                        <span>#{req.id} · {req.apiKeyLabel}</span>
                        <small>{req.provider ?? 'Unknown'} · TTFT {formatDuration(req.ttftMs)}</small>
                      </span>
                      <Button unstyled type="button" class="text-button" onclick={() => onInspect?.(req.id)}>Inspect</Button>
                    </li>
                  {/each}
                </ul>
              {/if}
            </div>
          {/each}
        </div>
      </div>
    {/if}
  </div>
</section>
