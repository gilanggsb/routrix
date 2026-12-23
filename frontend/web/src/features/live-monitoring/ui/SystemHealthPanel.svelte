<script lang="ts">
  import type { GatewayHealth } from '../logic/types.ts';
  import {
    formatBytes,
    formatThroughput,
    formatUptime,
    smoothPathsWithGaps
  } from '../logic/monitoring-pure.ts';
  import CardInfoButton from './CardInfoButton.svelte';

  let { health }: { health: GatewayHealth | null } = $props();

  const SVG_W = 360;
  const SVG_H = 96;
  const PAD_LEFT = 40;
  const PAD_RIGHT = 10;
  const PAD_TOP = 10;
  const PAD_BOTTOM = 16;
  const PLOT_W = SVG_W - PAD_LEFT - PAD_RIGHT;
  const PLOT_H = SVG_H - PAD_TOP - PAD_BOTTOM;
  const BASELINE_Y = SVG_H - PAD_BOTTOM;

  const history = $derived(health?.history ?? []);
  const networkBytesPerSec = $derived(
    health?.network && health.network.received !== null && health.network.transmitted !== null
      ? health.network.received + health.network.transmitted
      : null
  );

  function buildSpark(rawValues: Array<number | null>, minMax: number, formatTick: (v: number) => string) {
    const valid = rawValues.filter((v): v is number => v !== null && Number.isFinite(v));
    if (valid.length === 0) return null;
    const maxScale = Math.max(minMax, ...valid);
    const pts = rawValues.map((val, idx) =>
      val === null || !Number.isFinite(val)
        ? null
        : {
            x: rawValues.length <= 1 ? PAD_LEFT : PAD_LEFT + (idx / (rawValues.length - 1)) * PLOT_W,
            y: BASELINE_Y - Math.min(1, Math.max(0, val / maxScale)) * PLOT_H
          }
    );
    const lines = smoothPathsWithGaps(pts, BASELINE_Y, PAD_TOP);
    if (lines.length === 0) return null;
    const areas: string[] = [];
    let seg: Array<{ x: number; y: number }> = [];
    let lineIdx = 0;
    const flush = () => {
      if (seg.length > 0 && lines[lineIdx]) {
        const first = seg[0];
        const last = seg[seg.length - 1];
        areas.push(`${lines[lineIdx]} L ${last.x.toFixed(1)} ${BASELINE_Y.toFixed(1)} L ${first.x.toFixed(1)} ${BASELINE_Y.toFixed(1)} Z`);
        lineIdx += 1;
      }
      seg = [];
    };
    for (const pt of pts) {
      if (!pt) flush();
      else seg.push(pt);
    }
    flush();
    const last = [...pts].reverse().find((p): p is { x: number; y: number } => p !== null);
    if (!last) return null;
    const ticks = [0, 0.5, 1].map((ratio) => ({
      y: BASELINE_Y - ratio * PLOT_H,
      label: formatTick(maxScale * ratio)
    }));
    return { lines, areas, last, ticks };
  }

  const cards = $derived([
    {
      key: 'cpu',
      badge: 'CPU',
      title: 'CPU usage',
      value: health?.cpuPercent === null || health?.cpuPercent === undefined ? 'Unavailable' : `${health.cpuPercent.toFixed(1)}%`,
      unit: 'of logical capacity',
      info: 'Process CPU utilization sampled via the OS probe abstraction (delta between ticks). Shows Unavailable until a baseline sample exists or on unsupported OSes.',
      color: '#78d4ff',
      spark: buildSpark(history.map((s) => s.cpuPercent), 100, (v) => `${Math.round(v)}%`)
    },
    {
      key: 'ram',
      badge: 'RAM',
      title: 'Memory usage',
      value: health?.rssBytes === null || health?.rssBytes === undefined ? 'Unavailable' : formatBytes(health.rssBytes),
      unit: 'resident set size',
      info: 'Process resident set size (RSS) reported by the OS probe over the last 60 seconds.',
      color: '#c49bff',
      spark: buildSpark(
        history.map((s) => s.rssBytes),
        64 * 1024 * 1024,
        (v) => `${Math.round(v / (1024 * 1024))}M`
      )
    },
    {
      key: 'network',
      badge: 'NET',
      title: 'Network traffic',
      value: formatThroughput(networkBytesPerSec),
      unit: 'throughput',
      info: 'Combined RX/TX throughput sampled from non-loopback OS counters. Shows Unavailable when the platform exposes no safe counter without extra bindings.',
      color: '#7ce8b4',
      spark: buildSpark(
        history.map((s) => s.networkBytesPerSec),
        1024,
        (v) => (v >= 1024 * 1024 ? `${(v / (1024 * 1024)).toFixed(1)}M` : `${Math.round(v / 1024)}K`)
      )
    }
  ]);

  const processes = $derived(health?.processes ?? []);
</script>

<div class="health-stack">
  <div class="section-heading">
    <div>
      <h2>System Health</h2>
      <p>Gateway process resources, capacity, and component liveness.</p>
    </div>
    <span class="time-label">LAST 60 SECONDS</span>
  </div>

  <div class="health-metrics">
    {#each cards as card}
      <article class="monitor-card health-card has-info">
        <div class="metric-top">
          <span>{card.title}</span>
          <div class="card-head-actions">
            <span class={`metric-icon ${card.key}`}>{card.badge}</span>
            <CardInfoButton text={card.info} />
          </div>
        </div>
        <div class="metric-value">
          <strong>{card.value}</strong>
          <span>{card.unit}</span>
        </div>

        {#if card.spark}
          <svg class="sparkline" viewBox={`0 0 ${SVG_W} ${SVG_H}`} role="img" aria-label={`${card.title} trend`}>
            <defs>
              <linearGradient id={`health-grad-${card.key}`} x1="0" y1="0" x2="0" y2="1">
                <stop offset="0%" stop-color={card.color} stop-opacity="0.28" />
                <stop offset="100%" stop-color={card.color} stop-opacity="0.02" />
              </linearGradient>
            </defs>
            {#each card.spark.ticks as tick}
              <line class="spark-grid" x1={PAD_LEFT} x2={SVG_W - PAD_RIGHT} y1={tick.y} y2={tick.y} />
              <text class="spark-axis-label" x={PAD_LEFT - 6} y={tick.y + 3} text-anchor="end">{tick.label}</text>
            {/each}
            {#each card.spark.areas as area}
              <path d={area} fill={`url(#health-grad-${card.key})`} />
            {/each}
            {#each card.spark.lines as line}
              <path class={`spark-line ${card.key}`} d={line} />
            {/each}
            <circle class={`spark-halo ${card.key}`} cx={card.spark.last.x} cy={card.spark.last.y} r="7" />
            <circle class={`spark-dot ${card.key}`} cx={card.spark.last.x} cy={card.spark.last.y} r="3.5" />
          </svg>
        {:else}
          <div class="spark-empty">Awaiting probe samples on this platform</div>
        {/if}
      </article>
    {/each}
  </div>

  <div class="health-grid">
    <article class="monitor-card health-list has-info">
      <header class="card-head">
        <h3>Gateway details</h3>
        <CardInfoButton text="Process uptime, database size, SSE client count, and network throughput reported by the gateway." />
      </header>
      <dl class="detail-list">
        <div><dt>Uptime</dt><dd>{formatUptime(health?.uptimeSeconds)}</dd></div>
        <div><dt>Database size</dt><dd>{health ? formatBytes(health.dbSizeBytes) : 'Unavailable'}</dd></div>
        <div><dt>SSE connections</dt><dd>{health ? String(health.sseConnections) : 'Unavailable'}</dd></div>
        <div><dt>Active connections</dt><dd>{health?.activeConnections === null || health?.activeConnections === undefined ? 'Unavailable' : String(health.activeConnections)}</dd></div>
        <div><dt>Network traffic</dt><dd>{formatThroughput(networkBytesPerSec)}</dd></div>
        <div><dt>RSS memory</dt><dd>{health?.rssBytes === null || health?.rssBytes === undefined ? 'Unavailable' : formatBytes(health.rssBytes)}</dd></div>
      </dl>
    </article>

    <article class="monitor-card health-list has-info">
      <header class="card-head">
        <h3>Processes</h3>
        <CardInfoButton text="Liveness of real gateway subsystems reported by the server." />
      </header>
      {#if processes.length > 0}
        <ul class="process-list">
          {#each processes as proc}
            <li>
              <span class="process-name">
                <i class="process-dot" class:unavailable={proc.status !== 'running'} aria-hidden="true"></i>
                {proc.name}
              </span>
              <b class="process-status" class:unavailable={proc.status !== 'running'}>{proc.status}</b>
            </li>
          {/each}
        </ul>
      {:else}
        <div class="empty-state">Waiting for gateway health snapshot.</div>
      {/if}
    </article>
  </div>
</div>
