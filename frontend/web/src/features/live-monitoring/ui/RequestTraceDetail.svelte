<script lang="ts">
  import type { MonitoringRequest } from '../logic/types.ts';
  import {
    buildStackedSegments,
    formatBytes,
    formatContextWindowMax,
    formatDuration,
    formatRate,
    formatRequestStart,
    formatStageDetail,
    formatTokensCompact
  } from '../logic/monitoring-pure.ts';
  import CardInfoButton from './CardInfoButton.svelte';

  let { request }: { request: MonitoringRequest } = $props();

  const segments = $derived(buildStackedSegments(request.contextBreakdown, 320));
  const activeSegments = $derived(segments.filter((segment) => segment.value > 0));
  const emptySegments = $derived(segments.filter((segment) => segment.value === 0));
  const totalContext = $derived(request.contextBreakdown?.total ?? 0);
  const contextMax = $derived(request.contextBreakdown?.contextWindowMax ?? null);
  const contextRatio = $derived(contextMax && contextMax > 0 ? Math.min(1, totalContext / contextMax) : 0);
  const meterTone = $derived(contextRatio >= 0.9 ? 'danger' : contextRatio >= 0.7 ? 'warn' : '');
  const loopLevel = $derived(request.agentLoop?.level ?? 'normal');
  const reqTotalBytes = $derived(
    request.requestHeaderBytes != null || request.requestBodyBytes != null
      ? (request.requestHeaderBytes ?? 0) + (request.requestBodyBytes ?? 0)
      : null
  );

  function stageMarkerClass(stage: string, hasWarning: boolean): string {
    if (hasWarning || stage === 'fallback') return 'warning';
    if (stage === 'error' || stage === 'cancelled') return 'error';
    if (stage === 'streaming' || stage === 'attempt' || stage === 'routing') return 'active';
    return 'complete';
  }
</script>

<div class="trace-head">
  <div class="trace-head-top">
    <div class="trace-title-group">
      <h3>Request #{request.id}</h3>
      <span class="trace-req-id">{request.model ?? 'Unknown model'}</span>
      <span class={`status-pill ${request.status}`}>{request.stage}</span>
    </div>
    <CardInfoButton text="Metadata only. Prompts, tool payloads, and raw API key values are never captured or displayed." />
  </div>

  <div class="trace-meta-row">
    {#if request.startedAtMs !== undefined}
      <span class="trace-meta-item"><span>Started</span><strong>{formatRequestStart(request.startedAtMs)}</strong></span>
    {/if}
    <span class="trace-meta-item"><span>Provider</span><strong>{request.provider ?? 'Unknown'}</strong></span>
    <span class="trace-meta-item"><span>Key</span><strong class="mono">{request.apiKeyLabel}</strong></span>
    <span class="trace-meta-item"><span>Client</span><strong class="mono">{request.clientHint ?? 'Unknown'}</strong></span>
    <span class="trace-meta-item"><span>TTFT</span><strong>{formatDuration(request.ttftMs)}</strong></span>
    <span class="trace-meta-item"><span>Avg output</span><strong>{formatRate(request.tokensPerSecond)}</strong></span>
  </div>
</div>

{#if request.agentLoop && loopLevel !== 'normal'}
  <div class={`trace-alert ${loopLevel}`} role="status">
    <strong>{loopLevel === 'danger' ? 'Suspected loop' : 'Watch'}:</strong>
    <span>{request.agentLoop.note} ({request.agentLoop.repeats}x observed)</span>
  </div>
{/if}

<div class="trace-body">
  <article class="trace-journey-col">
    <div class="trace-block-head">
      <h4>Routing journey</h4>
      <span>{request.stages.length} stages</span>
    </div>

    {#if request.stages.length > 0}
      <ol class="journey">
        {#each request.stages as stage, idx}
          <li class={`journey-stage ${stageMarkerClass(stage.stage, Boolean(stage.warning))}`}>
            <span class="journey-marker" aria-hidden="true"></span>
            <div class="journey-copy">
              <strong>{stage.stage.replace('_', ' ')}</strong>
              <span>{formatStageDetail(stage)}</span>
            </div>
            <div class="journey-time">
              <b>{stage.elapsedMs !== undefined ? formatDuration(stage.elapsedMs) : `#${idx + 1}`}</b>
              {#if stage.deltaMs !== undefined && idx > 0}
                <small>+{formatDuration(stage.deltaMs)}</small>
              {/if}
            </div>
          </li>
        {/each}
      </ol>
    {:else}
      <p class="readout-muted">No routing stages recorded yet.</p>
    {/if}
  </article>

  <div class="trace-side-col">
    <section class="trace-side-block">
      <div class="trace-block-head">
        <h4>Context window</h4>
        <span>{contextMax ? `${Math.round(contextRatio * 100)}% used` : 'Unknown max'}</span>
      </div>
      <div class="context-headline">
        <strong>{request.contextBreakdown ? formatTokensCompact(totalContext) : 'Unknown'}</strong>
        <span>/ {formatContextWindowMax(contextMax)}</span>
      </div>
      <svg class="svg-meter" viewBox="0 0 320 8" preserveAspectRatio="none" aria-label="Context window usage">
        <rect class="meter-track" width="320" height="8" rx="4" />
        <rect class={`meter-fill ${meterTone}`} width={contextRatio * 320} height="8" rx="4" />
      </svg>

      <div class="breakdown-wrap">
        <div class="trace-block-head">
          <h4>Context breakdown</h4>
          <span>{request.contextBreakdown ? `${totalContext.toLocaleString('en-US')} est. tok` : 'Not recorded'}</span>
        </div>
        <svg class="breakdown-bar" viewBox="0 0 320 10" preserveAspectRatio="none" role="img" aria-label="Stacked context token breakdown">
          <rect class="meter-track" width="320" height="10" rx="5" />
          {#each segments as segment}
            {#if segment.width > 0}
              <rect
                class={`breakdown-seg seg-${segment.key}`}
                x={segment.x}
                y="0"
                width={segment.width}
                height="10"
              />
            {/if}
          {/each}
        </svg>
        {#if totalContext > 0}
          <ul class="breakdown-rows">
            {#each activeSegments as segment}
              <li>
                <span class="breakdown-name">
                  <i class={`breakdown-swatch seg-${segment.key}`} aria-hidden="true"></i>
                  {segment.label}
                </span>
                <strong>{formatTokensCompact(segment.value)} tok<small>({segment.percent}%)</small></strong>
              </li>
            {/each}
          </ul>
          {#if emptySegments.length > 0}
            <p class="breakdown-empty-note">Not present: {emptySegments.map((segment) => segment.label).join(', ')}</p>
          {/if}
        {:else}
          <p class="breakdown-empty-note">No context breakdown recorded yet.</p>
        {/if}
      </div>
    </section>

    <section class="trace-side-block">
      <div class="trace-block-head">
        <h4>Traffic I/O</h4>
        <span>Metadata only</span>
      </div>
      <div class="io-pair">
        <div class="io-item">
          <span class="io-label">Request</span>
          <strong>{formatBytes(reqTotalBytes)}</strong>
          <span class="io-sub">
            Headers: <b>{formatBytes(request.requestHeaderBytes)}</b><br />
            Body: <b>{formatBytes(request.requestBodyBytes)}</b>
          </span>
        </div>
        <div class="io-item">
          <span class="io-label">Response</span>
          <strong>{formatBytes(request.responseBytes)}</strong>
          <span class="io-sub">
            Chunks: <b>{request.responseChunks ?? 'Unknown'}</b><br />
            Tokens: <b>{request.outputTokens ?? 'Unknown'}</b>
          </span>
        </div>
      </div>
    </section>

    <section class="trace-side-block">
      <div class="trace-block-head">
        <h4>Agent loop detection</h4>
        <span class={`status-pill ${loopLevel}`}>
          {loopLevel === 'danger' ? 'Suspected loop' : loopLevel === 'warn' ? 'Watch' : 'Normal'}
        </span>
      </div>
      <div class="loop-stat">
        <strong>{request.agentLoop?.repeats ?? 0}</strong>
        <span>fingerprint matches in window</span>
      </div>
      <p class="loop-note">{request.agentLoop?.note ?? 'No loop signal recorded for this request.'}</p>
    </section>
  </div>
</div>
