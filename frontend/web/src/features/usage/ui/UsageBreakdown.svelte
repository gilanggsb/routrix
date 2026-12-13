<script lang="ts">
  import type { UsageBreakdownDimension, UsageBreakdownItem, UsageBreakdownResponse } from '../../../lib/api-client';
  import { formatEstimatedUsd } from '../logic/daily-usage';

  interface Props {
    breakdown: UsageBreakdownResponse | null;
    loading: boolean;
    error: string;
  }

  let { breakdown, loading, error }: Props = $props();

  const dimensions: Array<{ key: keyof Pick<UsageBreakdownResponse, 'providers' | 'models' | 'accounts' | 'apiKeys'>; heading: string; label: string }> = [
    { key: 'providers', heading: 'Providers', label: 'provider' },
    { key: 'models', heading: 'Models', label: 'model' },
    { key: 'accounts', heading: 'Accounts', label: 'account' },
    { key: 'apiKeys', heading: 'API Keys', label: 'API key' }
  ];

  function dimensionItems(key: keyof Pick<UsageBreakdownResponse, 'providers' | 'models' | 'accounts' | 'apiKeys'>): UsageBreakdownDimension | null {
    return breakdown?.[key] ?? null;
  }

  function itemLabel(item: UsageBreakdownItem): string {
    return item.label || 'No label';
  }

  function formatNumber(value: number): string {
    return Number.isFinite(value) ? value.toLocaleString('en-US') : '—';
  }
</script>

<section class="rx-card usage-breakdown" aria-labelledby="usage-breakdown-heading" aria-busy={loading}>
  <div class="usage-section-heading">
    <div>
      <h2 id="usage-breakdown-heading">Top Usage Breakdown</h2>
      <p class="rx-muted">Top dimensions for the selected period. Values are aggregated from recorded gateway requests.</p>
    </div>
    {#if breakdown}<span class="rx-muted">Limit: {breakdown.limit}</span>{/if}
  </div>

  {#if loading}
    <p class="rx-muted" role="status">Loading usage breakdown…</p>
  {:else if error}
    <p class="rx-muted" role="status">Usage breakdown is unavailable.</p>
  {:else}
    <div class="usage-breakdown-grid">
      {#each dimensions as dimension}
        {@const data = dimensionItems(dimension.key)}
        <section class="usage-breakdown-card" aria-labelledby={`usage-breakdown-${dimension.key}`}>
          <div class="usage-section-heading compact">
            <h3 id={`usage-breakdown-${dimension.key}`}>{dimension.heading}</h3>
            {#if data?.truncated}<span class="rx-muted">Top {breakdown?.limit}</span>{/if}
          </div>
          {#if !data || data.items.length === 0}
            <p class="rx-muted">No {dimension.label} usage recorded.</p>
          {:else}
            <div class="rx-table-wrap">
              <table class="rx-table usage-breakdown-table">
                <thead>
                  <tr><th scope="col">{dimension.label}</th><th scope="col">Requests</th><th scope="col">Tokens</th><th scope="col">Cost (USD)</th></tr>
                </thead>
                <tbody>
                  {#each data.items as item}
                    <tr>
                      <th scope="row">{itemLabel(item)}</th>
                      <td>{formatNumber(item.requests)}</td>
                      <td>{formatNumber(item.totalTokens)}</td>
                      <td>{formatEstimatedUsd(item.cost)}</td>
                    </tr>
                  {/each}
                </tbody>
              </table>
            </div>
          {/if}
        </section>
      {/each}
    </div>
  {/if}
</section>
