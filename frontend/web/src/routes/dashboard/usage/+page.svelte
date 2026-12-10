<script lang="ts">
  import { onMount } from 'svelte';
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import {
    apiRequest,
    formatApiError,
    type RequestDetailItem,
    type UsageHistoryItem,
    type UsageStatsResponse
  } from '../../../lib/api-client';
  import './usage.css';

  let stats: UsageStatsResponse | null = $state(null);
  let history: UsageHistoryItem[] = $state([]);
  let details: RequestDetailItem[] = $state([]);
  let selectedDetail: RequestDetailItem | null = $state(null);
  let loading = $state(true);
  let errorMsg = $state('');

  async function loadUsage() {
    loading = true;
    errorMsg = '';
    const [statsRes, historyRes, detailsRes] = await Promise.all([
      apiRequest<UsageStatsResponse>('/api/usage/stats'),
      apiRequest<{ history: UsageHistoryItem[] }>('/api/usage/history'),
      apiRequest<{ details: RequestDetailItem[] }>('/api/usage/request-details')
    ]);
    loading = false;

    if (statsRes.ok) stats = statsRes.data;
    else errorMsg = formatApiError(statsRes);

    if (historyRes.ok) history = historyRes.data.history;
    else if (!errorMsg) errorMsg = formatApiError(historyRes);

    if (detailsRes.ok) details = detailsRes.data.details;
    else if (!errorMsg) errorMsg = formatApiError(detailsRes);
  }

  onMount(() => {
    void loadUsage();
  });
</script>

<svelte:head>
  <title>Usage &amp; Details | Routrix</title>
</svelte:head>

<DashboardShell
  title="Usage &amp; Redacted Request Details"
  subtitle="SQLite usage rollup, call history, and recursively scrubbed request detail records."
>
  <div class="usage-page">
    {#if errorMsg}
      <div class="rx-banner error" role="alert">{errorMsg}</div>
    {/if}

    <section class="rx-grid cols-3" aria-label="Usage Totals">
      <div class="rx-card stat-card">
        <span class="rx-muted">Total Requests</span>
        <strong>{loading ? '…' : stats?.totalRequests ?? 0}</strong>
      </div>
      <div class="rx-card stat-card">
        <span class="rx-muted">Prompt / Completion Tokens</span>
        <strong>
          {loading ? '…' : `${stats?.totalPromptTokens ?? 0} / ${stats?.totalCompletionTokens ?? 0}`}
        </strong>
      </div>
      <div class="rx-card stat-card">
        <span class="rx-muted">Estimated Cost</span>
        <strong>{loading ? '…' : `$${(stats?.totalCost ?? 0).toFixed(4)}`}</strong>
      </div>
    </section>

    <section class="rx-card" aria-labelledby="history-heading">
      <div class="rx-actions">
        <h2 id="history-heading">Recent Usage History</h2>
        <button class="rx-btn secondary small" type="button" onclick={() => void loadUsage()} disabled={loading}>
          Refresh
        </button>
      </div>
      {#if loading}
        <p class="rx-muted">Loading usage history…</p>
      {:else if history.length === 0}
        <p class="rx-muted">No gateway requests recorded yet.</p>
      {:else}
        <div class="rx-table-wrap">
          <table class="rx-table">
            <thead>
              <tr>
                <th>Time</th>
                <th>Endpoint</th>
                <th>Provider</th>
                <th>Model</th>
                <th>Prompt</th>
                <th>Completion</th>
              </tr>
            </thead>
            <tbody>
              {#each history as row}
                <tr>
                  <td class="rx-mono">{row.timestamp}</td>
                  <td class="rx-mono">{row.endpoint ?? '-'}</td>
                  <td><span class="rx-badge">{row.provider ?? '-'}</span></td>
                  <td class="rx-mono">{row.model ?? '-'}</td>
                  <td>{row.promptTokens}</td>
                  <td>{row.completionTokens}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </section>

    <section class="rx-card" aria-labelledby="details-heading">
      <h2 id="details-heading">Sanitized Request Details</h2>
      {#if loading}
        <p class="rx-muted">Loading sanitized request details…</p>
      {:else if details.length === 0}
        <p class="rx-muted">No request details captured.</p>
      {:else}
        <div class="rx-table-wrap">
          <table class="rx-table">
            <thead>
              <tr>
                <th>Detail ID</th>
                <th>Timestamp</th>
                <th>Model</th>
                <th>Status</th>
                <th>Inspect</th>
              </tr>
            </thead>
            <tbody>
              {#each details as det}
                <tr>
                  <td class="rx-mono">{det.id}</td>
                  <td class="rx-mono">{det.timestamp}</td>
                  <td class="rx-mono">{det.model ?? '-'}</td>
                  <td><span class="rx-badge">{det.status}</span></td>
                  <td>
                    <button
                      class="rx-btn secondary small"
                      type="button"
                      onclick={() => (selectedDetail = selectedDetail?.id === det.id ? null : det)}
                    >
                      {selectedDetail?.id === det.id ? 'Hide JSON' : 'Inspect JSON'}
                    </button>
                  </td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>

        {#if selectedDetail}
          <pre class="detail-json">{JSON.stringify(selectedDetail.data, null, 2)}</pre>
        {/if}
      {/if}
    </section>
  </div>
</DashboardShell>
