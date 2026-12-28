<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { RefreshCw } from '@lucide/svelte';
  import type { RequestDetailItem } from '../../../lib/api-client';
  import type { UsageDetailsFilters, UsageHistoryPagination } from '../services/usage-api';
  import RequestDetailModal from './RequestDetailModal.svelte';
  import UsageDetailsFilterBar from './UsageDetailsFilterBar.svelte';
  import UsageDetailsTable from './UsageDetailsTable.svelte';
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
      <Button
        variant="secondary" size="sm"
        type="button"
        onclick={resetFilters}
        disabled={loading || Object.keys(filters).length === 0}
      >
        Reset filters
      </Button>
      <Button
        unstyled
        class="rx-icon-btn"
        type="button"
        onclick={onrefresh}
        disabled={loading}
        aria-label="Refresh"
        title="Refresh"
      >
        <RefreshCw size={15} />
      </Button>
    </div>
  </div>

  {#if optionsLoading}
    <p class="rx-muted" role="status">Loading provider and model options…</p>
  {:else if optionsError}
    <div class="rx-banner error" role="alert">
      <span>{optionsError}</span>
      <Button variant="secondary" size="sm" type="button" onclick={onoptionsrefresh}>Retry filter options</Button>
    </div>
  {:else if providerOptions.length === 0 && modelOptions.length === 0}
    <p class="rx-muted">No provider or model options available.</p>
  {/if}

  <p class="sr-only" aria-live="polite">{resultAnnouncement()}</p>

  <UsageDetailsFilterBar
    {filters}
    {providerOptions}
    {modelOptions}
    {optionsLoading}
    {optionsError}
    {statusError}
    onupdate={updateFilter}
    onstatus={updateStatus}
    onopencalendar={openCalendar}
  />

  {#if error}
    <div class="rx-banner error" role="alert">
      <span>{error}</span>
      <Button variant="secondary" size="sm" type="button" onclick={onrefresh} disabled={loading}>Try again</Button>
    </div>
  {:else if loading}
    <p class="rx-muted">Loading sanitized request details…</p>
  {:else if details.length === 0}
    <p class="rx-muted">No request details match these filters.</p>
  {:else}
    <UsageDetailsTable {details} bind:selectedDetail />
  {/if}

  {#if pagination}
    <nav class="usage-pagination" aria-label="Request details pages">
      <span class="sr-only" aria-live="polite">Page {pagination.page} of {pagination.totalPages || 1}, {pagination.total} total request details.</span>
      <span class="rx-muted">Page {pagination.page} of {pagination.totalPages || 1} · {pagination.total} total</span>
      <Button variant="secondary" size="sm" type="button" onclick={() => onpage(pagination.page - 1)} disabled={loading || pagination.page <= 1}>Previous</Button>
      <Button variant="secondary" size="sm" type="button" onclick={() => onpage(pagination.page + 1)} disabled={loading || pagination.totalPages === 0 || pagination.page >= pagination.totalPages}>Next</Button>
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
