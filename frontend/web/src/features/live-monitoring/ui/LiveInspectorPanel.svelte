<script lang="ts">
  import type { MonitoringRequest, MonitoringFilter } from '../logic/types.ts';
  import { formatBytes, formatDuration, formatContextWindowMax, matchesFilters } from '../logic/monitoring-pure.ts';
  import CardInfoButton from './CardInfoButton.svelte';
  let { requests }: { requests: MonitoringRequest[] } = $props();
  let filter = $state<MonitoringFilter>({});
  let selected = $state<MonitoringRequest | null>(null);
  const filtered = $derived(requests.filter((request) => matchesFilters(request, filter)));
  function set(key: keyof MonitoringFilter, value: string) { filter = { ...filter, [key]: value || undefined }; }
  function reset() { filter = {}; }
</script>

<section class="inspector-layout">
  <aside class="monitor-card request-rail" aria-label="Requests">
    <header class="card-heading"><div><h3>Requests <span class="count">{requests.length}</span></h3><p>{filtered.length} of {requests.length}</p></div><button class="text-button" type="button" onclick={reset}>Reset</button></header>
    <input id="ins-search" type="search" placeholder="Search ID, model, client, key…" aria-label="Search requests" value={filter.search ?? ''} oninput={(event) => set('search', event.currentTarget.value)} />
    <div class="select-row"><select aria-label="Provider" value={filter.provider ?? ''} onchange={(event) => set('provider', event.currentTarget.value)}><option value="">Provider</option>{#each [...new Set(requests.map((r) => r.provider).filter(Boolean))] as provider}<option>{provider}</option>{/each}</select><select aria-label="Status" value={filter.status ?? ''} onchange={(event) => set('status', event.currentTarget.value)}><option value="">Status</option><option value="active">Active</option><option value="completed">Completed</option><option value="error">Error</option><option value="loop">Loop / warn</option></select></div>
    <div class="request-scroll">{#each filtered as request}<button class:selected={selected?.id === request.id} class="request-row" type="button" onclick={() => (selected = request)}><strong>#{request.id} {request.model ?? 'Unknown'}</strong><span>{request.provider ?? 'Unknown'} · {request.status}</span></button>{:else}<div class="empty-state">No matching requests.<button class="text-button" type="button" onclick={reset}>Reset filters</button></div>{/each}</div>
  </aside>
  <div class="monitor-card trace-panel">{#if selected}<header class="card-heading"><div><h3>Request #{selected.id}</h3><p>{selected.provider ?? 'Unknown'} · {selected.model ?? 'Unknown'} · {selected.apiKeyLabel}</p></div><CardInfoButton text="Metadata only. Prompt and tool payloads are never displayed." /></header><div class="trace-body"><article><h4>Routing journey</h4>{#each selected.stages as stage}<div class="trace-step"><span class="trace-dot"></span><div><strong>{stage.stage}</strong><small>{stage.provider ?? 'Gateway'}{stage.warning ? ` · ${stage.warning}` : ''}</small></div></div>{:else}<p>No routing stages yet.</p>{/each}</article><article><h4>Context window</h4><strong class="context-total">{selected.contextBreakdown?.total ?? 0}</strong> / {formatContextWindowMax(selected.contextBreakdown?.contextWindowMax ?? null)}<h4>Traffic I/O</h4><dl><div><dt>Response</dt><dd>{formatBytes(selected.responseBytes)}</dd></div><div><dt>TTFT</dt><dd>{formatDuration(selected.ttftMs)}</dd></div><div><dt>Chunks</dt><dd>{selected.responseChunks ?? 'Unknown'}</dd></div></dl><h4>Agent loop detection</h4><span class="status-pill">{selected.agentLoop?.level ?? 'normal'}</span></article></div>{:else}<div class="empty-detail"><h3>Select a request</h3><p>Choose a live request to inspect its routing and context metadata.</p></div>{/if}</div>
</section>
