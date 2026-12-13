<script lang="ts">
  import type { RequestDetailItem } from '../../../lib/api-client';
  import { formatDetailJson, toggleSelectedDetail } from '../logic/usage-pure';
  import type { UsageDetailsFilters, UsageHistoryPagination } from '../services/usage-api';

  interface Props {
    details: RequestDetailItem[];
    filters: UsageDetailsFilters;
    providerOptions: string[];
    modelOptions: string[];
    optionsLoading: boolean;
    optionsError: string;
    pagination: UsageHistoryPagination | null;
    loading: boolean;
    error: string;
    onfilter: (filters: UsageDetailsFilters) => void;
    onpage: (page: number) => void;
    onrefresh: () => void;
    onoptionsrefresh: () => void;
  }

  let { details, filters, providerOptions, modelOptions, optionsLoading, optionsError, pagination, loading, error, onfilter, onpage, onrefresh, onoptionsrefresh }: Props = $props();
  let selectedDetail: RequestDetailItem | null = $state(null);
  let statusError = $state('');

  $effect(() => {
    details;
    selectedDetail = null;
  });

  function updateFilter(name: keyof UsageDetailsFilters, value: string) {
    const next = { ...filters };
    if (name === 'status') {
      if (value) next.status = Number(value);
      else delete next.status;
    } else if (value) {
      next[name] = value;
    } else {
      delete next[name];
    }
    onfilter(next);
  }

  function updateStatus(value: string) {
    statusError = '';
    if (!value) {
      updateFilter('status', '');
      return;
    }
    const status = Number(value);
    if (!Number.isInteger(status) || status < 100 || status > 599) {
      statusError = 'Enter an HTTP status from 100 to 599.';
      return;
    }
    updateFilter('status', String(status));
  }

  function resetFilters() {
    statusError = '';
    onfilter({});
  }

  function resultAnnouncement() {
    if (loading) return 'Loading sanitized request details.';
    if (error) return `Request details error: ${error}`;
    if (details.length === 0) return 'No request details match these filters.';
    const total = pagination?.total ?? details.length;
    const page = pagination?.page ?? 1;
    return `Showing ${details.length} request details on page ${page}; ${total} total.`;
  }

</script>

<section class="rx-card usage-details" aria-labelledby="details-heading" aria-busy={loading}>
  <div class="usage-section-heading compact">
    <div>
      <h2 id="details-heading">Sanitized Request Details</h2>
      <p class="rx-muted detail-filter-note">
        Detail filters are independent from the Usage period selector and use metadata only.
      </p>
    </div>
    <button class="rx-btn secondary small" type="button" onclick={onrefresh} disabled={loading}>Refresh</button>
  </div>

  {#if optionsLoading}
    <p class="rx-muted" role="status">Loading provider and model options…</p>
  {:else if optionsError}
    <div class="rx-banner error" role="alert">
      <span>{optionsError}</span>
      <button class="rx-btn secondary small" type="button" onclick={onoptionsrefresh}>Retry filter options</button>
    </div>
  {:else if providerOptions.length === 0 && modelOptions.length === 0}
    <p class="rx-muted">No provider or model options available.</p>
  {/if}

  <p class="sr-only" aria-live="polite">{resultAnnouncement()}</p>

  <div class="usage-detail-filters" aria-label="Request detail filters">
    <label>
      Provider
      <select value={filters.provider ?? ''} disabled={optionsLoading || !!optionsError} onchange={(event) => updateFilter('provider', (event.currentTarget as HTMLSelectElement).value)}>
        <option value="">All providers</option>
        {#each providerOptions as provider}
          <option value={provider}>{provider}</option>
        {/each}
      </select>
    </label>
    <label>
      Model
      <select value={filters.model ?? ''} disabled={optionsLoading || !!optionsError} onchange={(event) => updateFilter('model', (event.currentTarget as HTMLSelectElement).value)}>
        <option value="">All models</option>
        {#each modelOptions as model}
          <option value={model}>{model}</option>
        {/each}
      </select>
    </label>
    <label>
      <span>Status (100–599)</span>
      <input
        id="request-detail-status"
        type="number"
        min="100"
        max="599"
        step="1"
        inputmode="numeric"
        placeholder="100–599"
        value={filters.status?.toString() ?? ''}
        aria-describedby={statusError ? 'request-detail-status-error' : undefined}
        onchange={(event) => updateStatus((event.currentTarget as HTMLInputElement).value)}
      />
      {#if statusError}<span id="request-detail-status-error" class="field-error">{statusError}</span>{/if}
    </label>
    <label>
      Start date (UTC)
      <input type="date" value={filters.startDate ?? ''} onchange={(event) => updateFilter('startDate', (event.currentTarget as HTMLInputElement).value)} />
    </label>
    <label>
      End date (UTC)
      <input type="date" value={filters.endDate ?? ''} onchange={(event) => updateFilter('endDate', (event.currentTarget as HTMLInputElement).value)} />
    </label>
    <button class="rx-btn secondary small detail-filter-reset" type="button" onclick={resetFilters} disabled={loading || Object.keys(filters).length === 0}>
      Reset filters
    </button>
  </div>

  {#if error}
    <div class="rx-banner error" role="alert">
      <span>{error}</span>
      <button class="rx-btn secondary small" type="button" onclick={onrefresh} disabled={loading}>Try again</button>
    </div>
  {:else if loading}
    <p class="rx-muted">Loading sanitized request details…</p>
  {:else if details.length === 0}
    <p class="rx-muted">No request details match these filters.</p>
  {:else}
    <div class="rx-table-wrap">
      <table class="rx-table">
        <thead>
          <tr>
            <th>Detail ID</th>
            <th>Timestamp</th>
            <th>Provider</th>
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
              <td class="rx-mono">{det.provider ?? '-'}</td>
              <td class="rx-mono">{det.model ?? '-'}</td>
              <td><span class="rx-badge">{det.status}</span></td>
              <td>
                <button
                  class="rx-btn secondary small"
                  type="button"
                  onclick={() => (selectedDetail = toggleSelectedDetail(selectedDetail, det))}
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
      <pre class="detail-json">{formatDetailJson(selectedDetail)}</pre>
    {/if}
  {/if}

  {#if pagination}
    <nav class="usage-pagination" aria-label="Request details pages">
      <span class="sr-only" aria-live="polite">Page {pagination.page} of {pagination.totalPages || 1}, {pagination.total} total request details.</span>
      <span class="rx-muted">Page {pagination.page} of {pagination.totalPages || 1} · {pagination.total} total</span>
      <button class="rx-btn secondary small" type="button" onclick={() => onpage(pagination.page - 1)} disabled={loading || pagination.page <= 1}>Previous</button>
      <button class="rx-btn secondary small" type="button" onclick={() => onpage(pagination.page + 1)} disabled={loading || pagination.totalPages === 0 || pagination.page >= pagination.totalPages}>Next</button>
    </nav>
  {/if}
</section>
