<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import type { MonitoringFilter, MonitoringRequest } from '../logic/types.ts';
  import { formatDuration, formatRequestStart, matchesFilters } from '../logic/monitoring-pure.ts';
  import RequestTraceDetail from './RequestTraceDetail.svelte';

  let {
    requests,
    initialRequestId
  }: {
    requests: MonitoringRequest[];
    initialRequestId?: number | null;
  } = $props();

  let filter = $state<MonitoringFilter>({});
  let selectedId = $state<number | null>(null);

  $effect(() => {
    if (initialRequestId !== null && initialRequestId !== undefined) {
      selectedId = initialRequestId;
    }
  });

  $effect(() => {
    if (selectedId !== null && !requests.some((request) => request.id === selectedId)) {
      selectedId = null;
    }
  });

  const providers = $derived([...new Set(requests.map((r) => r.provider).filter((v): v is string => Boolean(v)))].sort());
  const keys = $derived([...new Set(requests.map((r) => r.apiKeyLabel).filter(Boolean))].sort());
  const filtered = $derived(requests.filter((request) => matchesFilters(request, filter)));
  const hasActiveFilter = $derived(Boolean(filter.search || filter.provider || filter.apiKeyLabel || filter.status));
  const selected = $derived(
    selectedId !== null ? requests.find((request) => request.id === selectedId) ?? null : null
  );

  function setFilter(key: keyof MonitoringFilter, value: string) {
    filter = { ...filter, [key]: value || undefined };
  }

  function reset() {
    filter = {};
  }
</script>

<div class="section-heading">
  <div>
    <h2>Live Inspector</h2>
    <p>Read-only metadata for the selected request. Prompts, tool payloads, and secret API key values are never shown.</p>
  </div>
  <span class="time-label">METADATA ONLY</span>
</div>

<section class="inspector-split">
  <aside class="monitor-card inspector-list" aria-label="Requests">
    <div class="rail-head">
      <div class="rail-title">
        <h3>Requests <span class="count-badge">{requests.length}</span></h3>
        <span class="rail-meta" role="status">{filtered.length} of {requests.length}</span>
      </div>
      {#if hasActiveFilter}
        <Button unstyled class="rail-reset-btn" type="button" onclick={reset}>Reset</Button>
      {/if}
    </div>

    <div class="rail-filters" role="search" aria-label="Filter requests">
      <label class="sr-only" for="ins-search">Search requests</label>
      <input
        id="ins-search"
        type="search"
        placeholder="Search ID, model, client, key…"
        aria-label="Search requests"
        autocomplete="off"
        value={filter.search ?? ''}
        oninput={(event) => setFilter('search', event.currentTarget.value)}
      />
      <div class="rail-select-row">
        <select aria-label="Provider" value={filter.provider ?? ''} onchange={(event) => setFilter('provider', event.currentTarget.value)}>
          <option value="">Provider</option>
          {#each providers as provider}
            <option value={provider}>{provider}</option>
          {/each}
        </select>
        <select aria-label="Key" value={filter.apiKeyLabel ?? ''} onchange={(event) => setFilter('apiKeyLabel', event.currentTarget.value)}>
          <option value="">Key</option>
          {#each keys as key}
            <option value={key}>{key}</option>
          {/each}
        </select>
        <select aria-label="Status" value={filter.status ?? ''} onchange={(event) => setFilter('status', event.currentTarget.value)}>
          <option value="">Status</option>
          <option value="active">Active</option>
          <option value="streaming">Streaming</option>
          <option value="completed">Completed</option>
          <option value="error">Error</option>
          <option value="loop">Loop / warn</option>
        </select>
      </div>
    </div>

    <div class="inspector-request-scroll" aria-label="Request list">
      {#each filtered as request (request.id)}
        <Button
          unstyled
          class={`inspector-row${selected?.id === request.id ? ' selected' : ''}`}
          type="button"
          onclick={() => (selectedId = request.id)}
        >
          <div class="request-row-top">
            <div class="request-model">
              <span class={`status-indicator ${request.stage}`} aria-hidden="true"></span>
              <strong>{request.model ?? 'Unknown'}</strong>
            </div>
            <b>#{request.id}</b>
          </div>
          <div class="request-row-bottom">
            <span class="request-meta-text">
              {request.provider ?? 'Unknown'} · {request.apiKeyLabel}{request.ttftMs !== null ? ` · ${formatDuration(request.ttftMs)}` : ''}
            </span>
            <span class="request-row-badges">
              {#if request.agentLoop && request.agentLoop.level !== 'normal'}
                <span class="loop-mini-badge" class:warn={request.agentLoop.level === 'warn'}>
                  {request.agentLoop.level === 'danger' ? 'Loop' : 'Watch'}
                </span>
              {/if}
              <span class={`request-state ${request.stage}`}>{request.status}</span>
            </span>
          </div>
          {#if request.startedAtMs !== undefined}
            <time class="request-time" datetime={new Date(request.startedAtMs).toISOString()}>{formatRequestStart(request.startedAtMs)}</time>
          {/if}
        </Button>
      {:else}
        <div class="empty-state">
          <p>{requests.length === 0 ? 'No requests recorded yet.' : 'No matching requests.'}</p>
          {#if hasActiveFilter}
            <Button unstyled class="filter-reset-btn" type="button" onclick={reset}>Reset filters</Button>
          {/if}
        </div>
      {/each}
    </div>
  </aside>

  <div class="monitor-card trace-panel has-info">
    {#if selected}
      <RequestTraceDetail request={selected} />
    {:else}
      <div class="empty-detail">
        <h3>Select a request</h3>
        <p>Choose a live or recent request from the left rail to inspect its routing journey, context breakdown, and traffic metadata.</p>
      </div>
    {/if}
  </div>
</section>
