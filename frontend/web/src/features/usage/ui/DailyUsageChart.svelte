<script lang="ts">
  import type { UsageStatsResponse } from '../../../lib/api-client';
  import { dailyBarWidths, dailyUsage, formatEstimatedUsd, type DailyMetric } from '../logic/daily-usage';

  import type { UsagePeriod } from '../services/usage-api';

  let { stats, loading, period }: { stats: UsageStatsResponse | null; loading: boolean; period: UsagePeriod } = $props();
  let days = $derived(dailyUsage(stats?.daily));
  let metric: DailyMetric = $state('requests');
  let widths = $derived(dailyBarWidths(days, metric));
</script>

<section class="rx-card" aria-labelledby="daily-usage-heading">
  <h2 id="daily-usage-heading">Daily Usage</h2>
  <p class="rx-muted">
    Dates are UTC; days without recorded usage may be absent.
    {#if period === 'all'}All-time totals cover all records, but the chart shows at most the 90 most recent recorded days.
    {:else if period === '24h'}The rolling 24-hour window can include partial UTC days.
    {:else}Calendar periods include today through the current time, so today is partial.{/if}
  </p>
  {#if loading}
    <p class="rx-muted">Loading daily usage…</p>
  {:else if !stats}
    <p class="rx-muted">Daily usage is unavailable.</p>
  {:else if days.length === 0}
    <p class="rx-muted">No daily usage recorded yet.</p>
  {:else}
    <label for="daily-metric">Chart metric</label>
    <select id="daily-metric" bind:value={metric}>
      <option value="requests">Requests</option>
      <option value="tokens">Total tokens</option>
      <option value="cost">Estimated cost (USD)</option>
    </select>
    <p class="rx-muted">Bars show the selected metric relative to its highest recorded daily value. Values for each day are listed below.</p>
    <div class="rx-table-wrap">
      <table class="rx-table daily-usage-table">
        <thead><tr><th>Date</th><th>Requests</th><th>Total tokens</th><th>Estimated cost (USD)</th></tr></thead>
        <tbody>
          {#each days as day, index}
            <tr>
              <th scope="row">
                {day.dateKey}
                <span class="daily-bar-track" aria-hidden="true"><span class="daily-bar" style:width={`${widths[index]}%`}></span></span>
              </th>
              <td>{day.requests === null ? '—' : day.requests.toLocaleString('en-US')}</td>
              <td>{day.tokens === null ? '—' : day.tokens.toLocaleString('en-US')}</td>
              <td>{formatEstimatedUsd(day.cost)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  {/if}
</section>
