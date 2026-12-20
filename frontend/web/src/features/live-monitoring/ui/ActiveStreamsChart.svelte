<script lang="ts">
  import { steppedPath, formatClockTime } from '../logic/monitoring-pure.ts';
  import CardInfoButton from './CardInfoButton.svelte';
  import type { MonitoringSnapshot } from '../logic/types.ts';
  let { snapshot }: { snapshot: MonitoringSnapshot | null } = $props();
  let windowSize = $state(1);
  let pinned = $state(false);
  const points = $derived((snapshot?.windowBuckets ?? []).slice(-windowSize * 12).map((value, index, list) => ({ x: list.length === 1 ? 0 : index * 740 / (list.length - 1), y: 218 - Math.min(190, value * 28) })));
  const path = $derived(steppedPath(points));
  const last = $derived(snapshot?.serverTimeMs ?? Date.now());
</script>

<section class="monitor-card chart-card">
  <header class="card-heading"><div><h3>Active streams <span class="count">{snapshot?.metrics.activeStreams ?? 0}</span></h3><p>Active request concurrency over time</p></div><CardInfoButton text="Stepped lines show active streams by model over the selected window." /></header>
  <div class="window-toggle" role="group" aria-label="Time window">
    {#each [1, 5, 15] as size}<button class:chosen={windowSize === size} type="button" aria-pressed={windowSize === size} onclick={() => (windowSize = size)}>{size}m</button>{/each}
  </div>
  <div class="chart-readout">{pinned ? 'Pinned stream snapshot' : 'Hover, focus, or click a point to inspect details.'}</div>
  <svg class="stream-chart" viewBox="0 0 760 256" role="img" aria-label="Active streams over time">
    <defs><linearGradient id="stream-fill" x1="0" x2="0" y1="0" y2="1"><stop offset="0" stop-color="var(--rx-accent)" stop-opacity=".24" /><stop offset="1" stop-color="var(--rx-accent)" stop-opacity="0" /></linearGradient></defs>
    {#each [40, 100, 160, 220] as y}<line x1="0" x2="760" y1={y} y2={y} class="grid-line" />{/each}
    {#if path}<path d={`${path} V 240 H 0 Z`} fill="url(#stream-fill)" /><path d={path} class="stream-line" />{/if}
    <text x="0" y="252">{formatClockTime(last - 60000, false)}</text><text x="700" y="252">{formatClockTime(last, false)}</text>
  </svg>
  <div class="legend"><span class="legend-dot"></span>Active requests</div>
</section>
