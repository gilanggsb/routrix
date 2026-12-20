<script lang="ts">
  import type { GatewayHealth } from '../logic/types.ts';
  import { formatBytes } from '../logic/monitoring-pure.ts';
  import CardInfoButton from './CardInfoButton.svelte';
  let { health }: { health: GatewayHealth | null } = $props();
  const series = [18, 32, 24, 40, 36, 48, 42, 54];
  function path(values: number[]) { return values.map((value, index) => `${index ? 'L' : 'M'} ${index * 50} ${80 - value}`).join(' '); }
  function formatHealthMetric(value: number | null | undefined, formatter: (value: number) => string): string {
    if (health == null) return 'Unavailable';
    return value == null ? 'Unknown' : formatter(value);
  }
</script>

<section class="health-grid"><div class="health-sparklines">{#each [{ label: 'CPU', value: health?.cpuPercent, data: series }, { label: 'RAM', value: health?.rssBytes, data: series.map((v) => v + 12) }, { label: 'Network', value: health?.network?.received, data: series.map((v) => v - 4) }] as metric}<article class="monitor-card health-card"><header class="card-heading"><div><h3>{metric.label}</h3><strong>{formatHealthMetric(metric.value, (value) => metric.label === 'CPU' ? `${value}%` : formatBytes(value))}</strong></div><CardInfoButton text={`${metric.label} gateway metric over the recent window.`} /></header><svg class="sparkline" viewBox="0 0 350 96" preserveAspectRatio="none" aria-label={`${metric.label} trend`}><path d={`${path(metric.data)} L 350 96 L 0 96 Z`} class="spark-area" /><path d={path(metric.data)} class="spark-line" /></svg></article>{/each}</div><div class="health-grid details"><article class="monitor-card"><header class="card-heading"><h3>Gateway details</h3><CardInfoButton text="Process and database health reported by the gateway." /></header><dl><div><dt>Uptime</dt><dd>{health ? `${Math.floor(health.uptimeSeconds / 3600)}h` : 'Unavailable'}</dd></div><div><dt>Database size</dt><dd>{formatHealthMetric(health?.dbSizeBytes, formatBytes)}</dd></div><div><dt>Active connections</dt><dd>{formatHealthMetric(health?.activeConnections, (value) => String(value))}</dd></div></dl></article><article class="monitor-card"><header class="card-heading"><h3>Processes</h3><CardInfoButton text="Gateway process status." /></header><ul class="process-list"><li>router <b>Running</b></li><li>scheduler <b>Running</b></li><li>metrics <b>Running</b></li></ul></article></div></section>
