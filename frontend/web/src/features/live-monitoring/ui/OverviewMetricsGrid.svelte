<script lang="ts">
  import type { MonitoringMetrics } from '../logic/types.ts';
  import { formatDuration, formatRate } from '../logic/monitoring-pure.ts';
  import CardInfoButton from './CardInfoButton.svelte';

  let { metrics }: { metrics: MonitoringMetrics | null } = $props();

  const cards = $derived([
    {
      label: 'Median TTFT',
      value: metrics?.medianTtftMs === null || metrics?.medianTtftMs === undefined ? 'Unknown' : formatDuration(metrics.medianTtftMs),
      info: 'Median time to first content token across tracked active requests.',
      tone: ''
    },
    {
      label: 'Output rate',
      value: formatRate(metrics?.outputTokensPerSecond),
      info: 'Sum of reported output tokens per second across active streaming requests.',
      tone: ''
    },
    {
      label: 'Retries',
      value: metrics?.retries === null || metrics?.retries === undefined ? 'Unknown' : String(metrics.retries),
      info: 'Observed retry/fallback attempts across currently active tracked requests.',
      tone: ''
    },
    {
      label: 'Fallbacks',
      value: String(metrics?.fallbacks ?? 0),
      info: 'Fallback transitions recorded in active request routing journeys.',
      tone: ''
    },
    {
      label: 'Provider health',
      value: metrics?.providerHealth ?? 'Unknown',
      info: 'Derived from tracked active fallbacks and recent error ratio.',
      tone: metrics?.providerHealth ?? ''
    }
  ]);
</script>

<div class="compact-metrics" aria-label="Request metrics">
  {#each cards as card}
    <article class="monitor-card metric-card has-info">
      <div class="metric-head">
        <span>{card.label}</span>
        <CardInfoButton text={card.info} />
      </div>
      <strong class={card.tone}>{card.value}</strong>
    </article>
  {/each}
</div>
