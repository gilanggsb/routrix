<script lang="ts">
  import { Calendar, RefreshCw } from '@lucide/svelte';
  import type { RequestDetailItem } from '../../../lib/api-client';
  import { formatUserDateTime, formatUserTimeZoneLabel } from '../../../lib/datetime';
  import { toggleSelectedDetail } from '../logic/usage-pure';
  import {
    extractPrivacyBadgeInfo,
    formatGuardErrorTitle,
    formatPrivacyBadgeTitle
  } from '../../settings/logic/privacy-pure';
  import type { UsageDetailsFilters, UsageHistoryPagination } from '../services/usage-api';
  import RequestDetailModal from './RequestDetailModal.svelte';
  import UtcCalendarModal from './UtcCalendarModal.svelte';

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
  let calendarOpen = $state(false);
  let calendarTarget = $state<'start' | 'end'>('start');

  const timeZoneLabel = formatUserTimeZoneLabel();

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

  function openCalendar(target: 'start' | 'end') {
    calendarTarget = target;
    calendarOpen = true;
  }

  function applyCalendarRange(startDate: string | null, endDate: string | null) {
    const next = { ...filters };
    if (startDate) next.startDate = startDate;
    else delete next.startDate;
    if (endDate) next.endDate = endDate;
    else delete next.endDate;
    calendarOpen = false;
    onfilter(next);
  }

  function clearCalendarRange() {
    const next = { ...filters };
    delete next.startDate;
    delete next.endDate;
    calendarOpen = false;
    onfilter(next);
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
    <div class="detail-header-actions">
      <button
        class="rx-btn secondary small"
        type="button"
        onclick={resetFilters}
        disabled={loading || Object.keys(filters).length === 0}
      >
        Reset filters
      </button>
      <button
        class="rx-icon-btn"
        type="button"
        onclick={onrefresh}
        disabled={loading}
        aria-label="Refresh"
        title="Refresh"
      >
        <RefreshCw size={15} />
      </button>
    </div>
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
    <div class="detail-date-field">
      <span class="detail-field-label" id="detail-start-date-label">Start date (UTC)</span>
      <button
        type="button"
        class="detail-date-trigger"
        aria-labelledby="detail-start-date-label"
        aria-haspopup="dialog"
        onclick={() => openCalendar('start')}
      >
        <span class:placeholder={!filters.startDate}>{filters.startDate ?? 'YYYY-MM-DD'}</span>
        <Calendar size={15} />
      </button>
    </div>
    <div class="detail-date-field">
      <span class="detail-field-label" id="detail-end-date-label">End date (UTC)</span>
      <button
        type="button"
        class="detail-date-trigger"
        aria-labelledby="detail-end-date-label"
        aria-haspopup="dialog"
        onclick={() => openCalendar('end')}
      >
        <span class:placeholder={!filters.endDate}>{filters.endDate ?? 'YYYY-MM-DD'}</span>
        <Calendar size={15} />
      </button>
    </div>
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
    <div class="rx-table-wrap details-table-wrap">
      <table class="rx-table usage-details-table">
        <thead>
          <tr>
            <th>Detail ID</th>
            <th title={`Local time (${timeZoneLabel})`}>Time</th>
            <th>Provider</th>
            <th>Model</th>
            <th class="center">Status</th>
            <th class="right">Inspect</th>
          </tr>
        </thead>
        <tbody>
          {#each details as det}
            {@const reqMeta = det.data && typeof det.data === 'object' ? (det.data as Record<string, unknown>).request : null}
            {@const requestedModel = reqMeta && typeof reqMeta === 'object' && typeof (reqMeta as Record<string, unknown>).requestedModel === 'string' ? ((reqMeta as Record<string, unknown>).requestedModel as string) : null}
            {@const privacy = extractPrivacyBadgeInfo(det.data)}
            <tr>
              <td class="rx-mono detail-id-cell" title={det.id}>{det.id}</td>
              <td class="rx-mono usage-time-cell" title={det.timestamp}>
                {formatUserDateTime(det.timestamp)}
              </td>
              <td class="rx-mono detail-provider-cell" title={det.provider ?? '-'}>
                {det.provider ?? '-'}
              </td>
              <td class="rx-mono">
                <div class="usage-model-inline">
                  <span class="usage-model-text" title={det.model ?? '-'}>{det.model ?? '-'}</span>
                  {#if requestedModel && requestedModel !== det.model}
                    <span class="via-badge">via {requestedModel}</span>
                  {/if}
                </div>
              </td>
              <td class="center">
                <div class="detail-status-badges">
                  <span class="rx-badge">{det.status}</span>
                  {#if privacy}
                    <span
                      class="rx-badge privacy-badge"
                      class:privacy-badge-danger={privacy.blocked}
                      class:privacy-badge-info={!privacy.blocked && privacy.count > 0}
                      class:ok={!privacy.blocked && privacy.count === 0 && privacy.mode !== 'off'}
                      title={formatPrivacyBadgeTitle(privacy)}
                    >
                      {privacy.blocked
                        ? `Blocked · ${privacy.count}`
                        : `${privacy.count} ${privacy.count === 1 ? 'finding' : 'findings'}`}
                    </span>
                    {#if privacy.redacted > 0}
                      <span class="rx-badge privacy-badge privacy-badge-info" title={formatPrivacyBadgeTitle(privacy)}>
                        {privacy.redacted} redacted{privacy.restore ? ` · ${privacy.restore.restored} restored` : ''}
                      </span>
                    {/if}
                    {#if privacy.shadow}
                      <span
                        class="rx-badge privacy-badge"
                        class:privacy-badge-danger={!privacy.shadow.ok}
                        class:ok={privacy.shadow.ok}
                        title={formatPrivacyBadgeTitle(privacy)}
                      >
                        {privacy.shadow.ok
                          ? 'shadow ok'
                          : `shadow failed · ${privacy.shadow.stage}/${privacy.shadow.reason}`}
                      </span>
                    {/if}
                    {#if privacy.guardError}
                      <span
                        class="rx-badge privacy-badge privacy-badge-danger"
                        role="status"
                        title={formatGuardErrorTitle(privacy.guardError)}
                      >
                        privacy error · {privacy.guardError.stage}/{privacy.guardError.reason}
                      </span>
                    {/if}
                  {/if}
                </div>
              </td>
              <td class="right">
                <button
                  class="rx-btn secondary small detail-inspect-btn"
                  type="button"
                  onclick={() => (selectedDetail = toggleSelectedDetail(selectedDetail, det))}
                >
                  Inspect JSON
                </button>
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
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

<RequestDetailModal
  detail={selectedDetail}
  onclose={() => (selectedDetail = null)}
/>

<UtcCalendarModal
  open={calendarOpen}
  target={calendarTarget}
  startDate={filters.startDate ?? null}
  endDate={filters.endDate ?? null}
  onapply={applyCalendarRange}
  onclear={clearCalendarRange}
  onclose={() => (calendarOpen = false)}
/>

<style>
  .detail-status-badges {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: 0.35rem;
  }

  .privacy-badge {
    white-space: nowrap;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .privacy-badge-info {
    background: rgba(120, 212, 255, 0.14);
    color: var(--rx-accent);
  }

  .privacy-badge-danger {
    background: var(--rx-danger-bg);
    color: var(--rx-danger);
  }
</style>
