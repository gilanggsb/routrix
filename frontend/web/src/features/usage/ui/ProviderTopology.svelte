<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import { untrack } from 'svelte';
  import {
    buildTopologyLayout,
    type ActiveRequestSnapshot,
    type TopologyProviderInput
  } from '../logic/topology';

  interface Props {
    providers: TopologyProviderInput[];
    activeRequests: ActiveRequestSnapshot[];
    lastProvider: string | null;
    errorProvider: string | null;
    loading?: boolean;
  }

  const FE_ACTIVE_TIMEOUT_MS = 60_000;
  const PARTICLE_DURATIONS = ['0.75s', '0.95s', '1.15s'] as const;

  let {
    providers,
    activeRequests,
    lastProvider,
    errorProvider,
    loading = false
  }: Props = $props();

  let firstSeenByProvider = $state<Record<string, number>>({});
  let nowMs = $state(Date.now());
  let zoom = $state(1);
  let panX = $state(0);
  let panY = $state(0);
  let dragging = $state(false);
  let dragStart = { x: 0, y: 0, panX: 0, panY: 0 };

  $effect(() => {
    const current = new Set(activeRequests.map((r) => r.provider.toLowerCase()));
    const now = Date.now();
    // untrack: reading firstSeenByProvider here must not make this effect
    // depend on it, or writing it would re-run the effect forever.
    untrack(() => {
      const prev = firstSeenByProvider;
      const next: Record<string, number> = {};
      for (const key of current) {
        next[key] = prev[key] ?? now;
      }
      firstSeenByProvider = next;
    });
    if (current.size === 0) return;
    nowMs = now;
    const timer = setInterval(() => {
      nowMs = Date.now();
    }, 1000);
    return () => clearInterval(timer);
  });

  let activeProviders = $derived.by(() => {
    const active = new Set<string>();
    for (const req of activeRequests) {
      const key = req.provider.toLowerCase();
      const seenAt = firstSeenByProvider[key];
      if (!seenAt || nowMs - seenAt < FE_ACTIVE_TIMEOUT_MS) {
        active.add(key);
      }
    }
    return active;
  });

  let layout = $derived(
    buildTopologyLayout(providers, activeProviders, lastProvider, errorProvider)
  );

  let viewBox = $derived.by(() => {
    const { minX, minY, width, height } = layout.bounds;
    const vw = width / zoom;
    const vh = height / zoom;
    const cx = minX + width / 2 - panX;
    const cy = minY + height / 2 - panY;
    return `${(cx - vw / 2).toFixed(1)} ${(cy - vh / 2).toFixed(1)} ${vw.toFixed(1)} ${vh.toFixed(1)}`;
  });

  function zoomIn() {
    zoom = Math.min(2.2, Number((zoom * 1.2).toFixed(2)));
  }

  function zoomOut() {
    zoom = Math.max(0.5, Number((zoom / 1.2).toFixed(2)));
  }

  function resetView() {
    zoom = 1;
    panX = 0;
    panY = 0;
  }

  function handlePointerDown(event: PointerEvent) {
    if (event.button !== 0) return;
    dragging = true;
    dragStart = { x: event.clientX, y: event.clientY, panX, panY };
    (event.currentTarget as SVGSVGElement).setPointerCapture?.(event.pointerId);
  }

  function handlePointerMove(event: PointerEvent) {
    if (!dragging) return;
    const svg = event.currentTarget as SVGSVGElement;
    const rect = svg.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return;
    const scale = Math.max(
      (layout.bounds.width / zoom) / rect.width,
      (layout.bounds.height / zoom) / rect.height
    );
    panX = dragStart.panX + (event.clientX - dragStart.x) * scale;
    panY = dragStart.panY + (event.clientY - dragStart.y) * scale;
  }

  function handlePointerUp() {
    dragging = false;
  }
</script>

<section class="rx-card topology-card" aria-label="Live Provider Topology">
  {#if loading && providers.length === 0}
    <div class="topology-empty">Loading provider topology…</div>
  {:else if providers.length === 0}
    <div class="topology-empty">No providers connected</div>
  {:else}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
    <svg
      class="topology-svg"
      class:dragging
      {viewBox}
      role="img"
      aria-label="Live routing topology graph"
      onpointerdown={handlePointerDown}
      onpointermove={handlePointerMove}
      onpointerup={handlePointerUp}
      onpointercancel={handlePointerUp}
    >
      <defs>
        <pattern id="topo-dots" width="24" height="24" patternUnits="userSpaceOnUse">
          <circle cx="1.5" cy="1.5" r="1" fill="color-mix(in srgb, var(--rx-text-muted) 14%, transparent)" />
        </pattern>
      </defs>

      <rect
        x={layout.bounds.minX - 600}
        y={layout.bounds.minY - 600}
        width={layout.bounds.width + 1200}
        height={layout.bounds.height + 1200}
        fill="url(#topo-dots)"
      />

      {#each layout.edges as edge (edge.id)}
        {#if edge.state === 'active'}
          <g class="topology-edge-active">
            <path d={edge.path} fill="none" stroke="var(--rx-accent)" stroke-width="7" stroke-opacity="0.28" stroke-linecap="round" />
            <path d={edge.path} fill="none" stroke="var(--rx-success)" stroke-width="3" stroke-opacity="0.85" stroke-linecap="round" />
            <path d={edge.path} fill="none" stroke="var(--rx-text)" stroke-width="1.4" stroke-linecap="round" />
            {#each PARTICLE_DURATIONS as dur, idx}
              <circle r={idx === 0 ? 3.5 : 2.4} fill={idx === 1 ? 'var(--rx-warning)' : 'var(--rx-accent)'} opacity="0.95">
                <animateMotion {dur} repeatCount="indefinite" path={edge.path} begin={`${idx * 0.18}s`} />
              </circle>
            {/each}
          </g>
        {:else}
          <path
            d={edge.path}
            fill="none"
            stroke={edge.color}
            stroke-width={edge.state === 'idle' ? 1.2 : 2.2}
            stroke-opacity={edge.state === 'idle' ? 0.45 : 0.85}
            stroke-linecap="round"
          />
        {/if}
      {/each}

      <!-- Center hub node -->
      <g class="topology-hub" class:powering={layout.hub.activeCount > 0} transform={`translate(${layout.hub.x}, ${layout.hub.y})`}>
        <rect
          width={layout.hub.width}
          height={layout.hub.height}
          rx="12"
          fill={layout.hub.activeCount > 0 ? 'color-mix(in srgb, var(--rx-warning) 14%, transparent)' : 'var(--rx-surface-solid)'}
          stroke={layout.hub.activeCount > 0 ? 'var(--rx-warning)' : 'var(--rx-accent)'}
          stroke-width={layout.hub.activeCount > 0 ? 2 : 1.5}
        />
        <rect x="14" y="10" width="24" height="24" rx="6" fill="var(--rx-warning-bg)" stroke="var(--rx-warning)" stroke-width="1" />
        <text x="26" y="26" text-anchor="middle" fill="var(--rx-warning)" font-size="11" font-weight="700">R</text>
        <text x="46" y="27" fill={layout.hub.activeCount > 0 ? 'var(--rx-warning)' : 'var(--rx-text)'} font-size="13" font-weight="700">Routrix</text>
        {#if layout.hub.activeCount > 0}
          <circle cx={layout.hub.width - 18} cy="22" r="9.5" fill="var(--rx-warning)" />
          <text x={layout.hub.width - 18} y="26" text-anchor="middle" fill="var(--rx-accent-ink)" font-size="11" font-weight="800">
            {layout.hub.activeCount}
          </text>
        {/if}
      </g>

      <!-- Provider nodes -->
      {#each layout.nodes as node (node.id)}
        <g transform={`translate(${node.x}, ${node.y})`}>
          <rect
            width={node.width}
            height={node.height}
            rx="10"
            fill="var(--rx-surface-muted)"
            stroke={node.active ? node.color : node.error ? 'var(--rx-danger)' : node.last ? 'var(--rx-warning)' : 'var(--rx-border)'}
            stroke-width={node.active || node.error ? 2 : 1.25}
          />
          <rect x="10" y="9" width="26" height="26" rx="6" fill={`color-mix(in srgb, ${node.color} 14%, transparent)`} />
          <text x="23" y="26" text-anchor="middle" fill={node.color} font-size="10.5" font-weight="700">
            {node.shortCode}
          </text>
          <text x="44" y="26" fill={node.active ? node.color : 'var(--rx-text)'} font-size="12.5" font-weight="600">
            {node.label.length > 15 ? `${node.label.slice(0, 14)}…` : node.label}
          </text>
          {#if node.active}
            <circle cx={node.width - 14} cy="22" r="4" fill={node.color} />
          {/if}
        </g>
      {/each}
    </svg>

    <div class="topology-controls" role="group" aria-label="Topology zoom controls">
      <Button unstyled type="button" onclick={zoomIn} aria-label="Zoom in" title="Zoom in">+</Button>
      <Button unstyled type="button" onclick={zoomOut} aria-label="Zoom out" title="Zoom out">−</Button>
      <Button unstyled type="button" onclick={resetView} aria-label="Fit view" title="Fit view">⊡</Button>
    </div>
  {/if}
</section>
