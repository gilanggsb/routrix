<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import type { MonitoringFilter, MonitoringRequest } from '../logic/types.ts';
  import { formatDuration, formatRequestStart, matchesFilters } from '../logic/monitoring-pure.ts';
  import CardInfoButton from './CardInfoButton.svelte';

  let {
    requests,
    activeCount,
    onInspect
  }: {
    requests: MonitoringRequest[];
    activeCount: number;
    onInspect: (requestId: number) => void;
  } = $props();

  let filter = $state<MonitoringFilter>({});
  const providers = $derived([...new Set(requests.map((r) => r.provider).filter((v): v is string => Boolean(v)))].sort());
  const keys = $derived([...new Set(requests.map((r) => r.apiKeyLabel).filter(Boolean))].sort());
  const filtered = $derived(requests.filter((request) => matchesFilters(request, filter)));

  function setFilter(key: keyof MonitoringFilter, value: string) {
    filter = { ...filter, [key]: value || undefined };
  }

  function reset() {
    filter = {};
  }
</script>

<section class="monitor-card has-info" aria-live="polite">
  <header class="card-head">
    <div class="card-head-title">
      <h3>Requests <span class="count-badge">{activeCount} active</span></h3>
    </div>
    <div class="card-head-actions">
      <span class="request-list-live"><span class="status-dot" aria-hidden="true"></span>LIVE</span>
      <CardInfoButton text="Overview lists tracked requests with quick provider, API key label, and status filters. Click any row to open Live Inspector." />
    </div>
  </header>

  <div class="list-filter-strip" aria-label="Filter requests">
    <label class="sr-only" for="ov-provider-filter">Overview provider filter</label>
    <select id="ov-provider-filter" value={filter.provider ?? ''} onchange={(e) => setFilter('provider', e.currentTarget.value)}>
      <option value="">All providers</option>
      {#each providers as provider}
        <option value={provider}>{provider}</option>
      {/each}
    </select>

    <label class="sr-only" for="ov-key-filter">Overview API key label filter</label>
    <select id="ov-key-filter" value={filter.apiKeyLabel ?? ''} onchange={(e) => setFilter('apiKeyLabel', e.currentTarget.value)}>
      <option value="">All keys</option>
      {#each keys as key}
        <option value={key}>{key}</option>
      {/each}
    </select>

    <label class="sr-only" for="ov-status-filter">Overview status filter</label>
    <select id="ov-status-filter" value={filter.status ?? ''} onchange={(e) => setFilter('status', e.currentTarget.value)}>
      <option value="">All statuses</option>
      <option value="streaming">Streaming</option>
      <option value="active">Active</option>
      <option value="completed">Completed</option>
      <option value="error">Error</option>
      <option value="loop">Loop / warning</option>
    </select>

    <Button unstyled type="button" class="filter-reset-btn" onclick={reset}>Reset</Button>
  </div>

  {#if filtered.length > 0}
    <div class="compact-request-scroll" aria-label="Request list">
      {#each filtered as request (request.id)}
        <Button unstyled type="button" class="compact-request-row" onclick={() => onInspect(request.id)}>
          <div class="request-row-top">
            <div class="request-model">
              <span class={`status-indicator ${request.stage}`} aria-hidden="true"></span>
              <strong>{request.model ?? 'Unknown model'}</strong>
            </div>
            <b>#{request.id}</b>
          </div>
          <div class="request-row-bottom">
            <span class="request-meta-text">
              {request.provider ?? 'Unknown'} · {request.apiKeyLabel}{request.clientHint ? ` · ${request.clientHint}` : ''}{request.ttftMs !== null ? ` · TTFT ${formatDuration(request.ttftMs)}` : ''}
            </span>
            <span class="request-row-badges">
              {#if request.agentLoop && request.agentLoop.level !== 'normal'}
                <span class="loop-mini-badge" class:warn={request.agentLoop.level === 'warn'}>
                  {request.agentLoop.level === 'danger' ? 'Loop' : 'Watch'}
                </span>
              {/if}
              <span class={`request-state ${request.stage}`}>{request.stage}</span>
            </span>
          </div>
          {#if request.startedAtMs !== undefined}
            <time class="request-time" datetime={new Date(request.startedAtMs).toISOString()}>{formatRequestStart(request.startedAtMs)}</time>
          {/if}
        </Button>
      {/each}
    </div>
  {:else}
    <div class="empty-state">
      <p>{requests.length === 0 ? 'No active or recent requests yet. Traffic will appear here as it arrives.' : 'No requests match the current filters.'}</p>
      {#if requests.length > 0}
        <Button unstyled type="button" class="filter-reset-btn" onclick={reset}>Reset filters</Button>
      {/if}
    </div>
  {/if}
</section>
