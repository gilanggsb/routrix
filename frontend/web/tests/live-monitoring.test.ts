import assert from 'node:assert/strict';
import { it } from 'node:test';
import {
  buildStackedSegments,
  formatAxisTicks,
  formatBytes,
  formatClockTime,
  formatContextWindowMax,
  formatDuration,
  formatRate,
  formatStageDetail,
  formatStageReason,
  formatThroughput,
  formatTokensCompact,
  formatUptime,
  matchesFilters,
  newestFirst,
  smoothPath,
  steppedPath,
  windowBucketCount,
  windowLabel
} from '../src/features/live-monitoring/logic/monitoring-pure.ts';
import type { MonitoringRequest, MonitoringSnapshot } from '../src/features/live-monitoring/logic/types.ts';
import { createMonitoringStream } from '../src/features/live-monitoring/services/monitoring-stream.ts';
import { API_ROUTES } from '../src/lib/routes.ts';

const request: MonitoringRequest = {
  id: 42,
  startedAtMs: 1000,
  model: 'gpt-4o',
  provider: 'openai',
  apiKeyLabel: 'Example.*[team]',
  clientHint: null,
  stage: 'streaming',
  status: 'active',
  stages: [{ stage: 'received' }, { stage: 'streaming' }],
  contextBreakdown: { system: 0, history: 0, tools: 0, results: 0, input: 2, total: 2, contextWindowMax: null },
  agentLoop: { level: 'warn', repeats: 2, note: 'Repeated request' },
  ttftMs: null,
  responseBytes: null,
  responseChunks: null,
  outputTokens: null,
  tokensPerSecond: null
};
const snapshot: MonitoringSnapshot = {
  serverTimeMs: 1000,
  windowBuckets: [],
  activeRequests: [request],
  recentRequests: [],
  metrics: {
    activeRequests: 1, activeStreams: 1, medianTtftMs: null, outputTokensPerSecond: null,
    queueDepth: null, retries: null, fallbacks: 0, providerHealth: null, rateLimitPercent: null
  },
  health: null
};

it('request list puts active requests first, then the newest', () => {
  const row = (id: number, status: MonitoringRequest['status'], startedAtMs: number) => ({ ...request, id, status, startedAtMs });
  const ordered = newestFirst({
    ...snapshot,
    activeRequests: [row(1, 'active', 100), row(4, 'active', 400)],
    recentRequests: [row(2, 'completed', 200), row(3, 'error', 500), row(5, 'completed', 300)]
  });
  assert.deepEqual(ordered.map(({ id }) => id), [4, 1, 3, 5, 2]);
  assert.deepEqual(newestFirst(null), []);
});

it('stepped paths stay horizontal until each discrete change, without curves or overshoot', () => {
  const points = [{ x: 0, y: 10 }, { x: 5, y: 0 }, { x: 10, y: 10 }];
  assert.equal(steppedPath(points), 'M 0.0 10.0 H 5.0 V 0.0 H 10.0 V 10.0');
  assert.equal(steppedPath(points.slice(0, 1)), 'M 0.0 10.0');
  assert.equal(steppedPath([]), '');
  assert.equal(steppedPath([{ x: NaN, y: 0 }]), '');
});

it('smooth sparkline handles empty and one-point series and clamps control points', () => {
  assert.equal(smoothPath([], 10, 0), '');
  assert.equal(smoothPath([{ x: 0, y: 4 }], 10, 0), 'M 0.0 4.0');
  assert.equal(smoothPath([{ x: 0, y: Infinity }], 10, 0), '');
  assert.equal(
    smoothPath([{ x: 0, y: 10 }, { x: 6, y: 0 }, { x: 12, y: 0 }], 10, 0),
    'M 0.0 10.0 C 1.0 8.3, 4.0 1.7, 6.0 0.0 C 8.0 0.0, 11.0 0.0, 12.0 0.0'
  );
});

it('clock labels are zero-padded with no negative offsets, even before epoch', () => {
  const local = new Date(2026, 11, 20, 3, 4, 5).getTime();
  assert.equal(formatClockTime(local), '03:04:05');
  assert.equal(formatClockTime(local, false), '03:04');
  assert.ok(/^\d{2}:\d{2}:\d{2}$/.test(formatClockTime(-1000)));
  assert.equal(formatClockTime(NaN), '');
});

it('units distinguish zero measurements and unknown values', () => {
  assert.equal(formatBytes(0), '0 B');
  assert.equal(formatBytes(1536), '1.5 KB');
  assert.equal(formatBytes(1048576), '1.00 MB');
  assert.equal(formatDuration(250), '250 ms');
  assert.equal(formatDuration(1250), '1.3 s');
  assert.equal(formatContextWindowMax(null), 'Unknown');
  assert.equal(formatContextWindowMax(128000), '128,000');
});

it('formats missing byte counts as unknown', () => {
  assert.equal(formatBytes(null), 'Unknown');
});

it('formats missing durations as unknown', () => {
  assert.equal(formatDuration(null), 'Unknown');
});

it('formats uptime, token rates, throughput, stage reasons, and compact tokens', () => {
  assert.equal(formatUptime(null), 'Unavailable');
  assert.equal(formatUptime(65), '1m 05s');
  assert.equal(formatUptime(3665), '1h 01m');
  assert.equal(formatUptime(90061), '1d 01h 01m');
  assert.equal(formatRate(null), 'Unknown');
  assert.equal(formatRate(71.4), '71 tok/s');
  assert.equal(formatThroughput(null), 'Unavailable');
  assert.equal(formatThroughput(2048), '2.0 KB/s');
  assert.equal(formatThroughput(2 * 1024 * 1024), '2.00 MB/s');
  assert.equal(formatBytes(2 * 1024 * 1024 * 1024), '2.00 GB');
  assert.equal(formatStageReason({ upstreamStatus: 429 }), 'HTTP 429');
  assert.equal(formatStageReason({ transport: null }), 'transport error');
  assert.equal(formatStageReason('timeout'), 'timeout');
  assert.equal(formatTokensCompact(950), '950');
  assert.equal(formatTokensCompact(12400), '12.4k');
  assert.equal(formatTokensCompact(128000), '128k');
});

it('computes window axis ticks and stacked breakdown segments without NaN', () => {
  assert.equal(windowBucketCount(1), 12);
  assert.equal(windowBucketCount(15), 180);
  assert.equal(windowLabel(1), '60 SECOND WINDOW');
  assert.equal(windowLabel(5), '5 MINUTE WINDOW');
  const end = new Date(2026, 11, 20, 12, 15, 0).getTime();
  const ticks15 = formatAxisTicks(end, 15, 4);
  assert.equal(ticks15.length, 4);
  assert.equal(ticks15[0].label, '12:00');
  assert.equal(ticks15[3].label, '12:15');
  assert.ok(ticks15.every((tick) => !tick.label.includes('-')));

  const segments = buildStackedSegments({
    system: 10, history: 50, tools: 20, results: 10, input: 10, total: 100, contextWindowMax: 200
  });
  assert.equal(segments.length, 5);
  assert.deepEqual(
    segments.map((segment) => segment.label),
    ['System prompt', 'History (assistant)', 'Tool schemas', 'Tool results', 'User input']
  );
  assert.equal(segments[0].x, 0);
  assert.equal(segments[0].width, 32);
  assert.equal(segments[1].x, 32);
  assert.equal(segments[1].width, 160);
  assert.equal(segments[4].x + segments[4].width, 320);

  const empty = buildStackedSegments(null);
  assert.equal(empty.length, 5);
  assert.ok(empty.every((segment) => segment.width === 0 && segment.percent === 0));
});

it('filters combine and search only allowlisted metadata as literal text', () => {
  const filters = { search: ' .*[TEAM] ', provider: 'openai', apiKeyLabel: request.apiKeyLabel, status: 'loop' } as const;
  assert.equal(matchesFilters(request, filters), true);
  assert.equal(matchesFilters(request, { ...filters, provider: 'other' }), false);
  assert.equal(matchesFilters(request, { ...filters, apiKeyLabel: 'other' }), false);
  assert.equal(matchesFilters(request, { ...filters, status: 'completed' }), false);
  assert.equal(matchesFilters(request, { ...filters, status: 'streaming' }), true);
  assert.equal(matchesFilters({ ...request, agentLoop: null }, filters), false);
  assert.equal(matchesFilters(request, { search: 'Repeated request' }), false);
  assert.equal(matchesFilters(request, { search: '42' }), true);
  assert.equal(matchesFilters({ ...request, provider: undefined }, { search: 'undefined' }), false);
  assert.equal(matchesFilters(request, { search: ' ' }), true);
  assert.deepEqual(snapshot.activeRequests.filter((row) => matchesFilters(row, { search: '<b>absent</b>' })), []);
});

class FakeSource {
  onmessage: ((event: { data: string }) => void) | null = null;
  onerror: ((event?: Event) => void) | null = null;
  closed = false;
  close() { this.closed = true; }
  send(data: unknown) { this.onmessage?.({ data: JSON.stringify(data) }); }
}

function streamHarness(options: NonNullable<Parameters<typeof createMonitoringStream>[1]> = {}) {
  const sources: FakeSource[] = [];
  const timers = new Map<number, { run: () => void; delay: number }>();
  const views: Parameters<Parameters<typeof createMonitoringStream>[0]>[0][] = [];
  const redirects: string[] = [];
  let timerId = 0;
  const stream = createMonitoringStream((view) => views.push(view), {
    createSource: (url) => {
      assert.equal(url, API_ROUTES.monitoringStream);
      const source = new FakeSource();
      sources.push(source);
      return source;
    },
    prefersReducedMotion: () => false,
    checkSession: async () => 'authenticated',
    onRedirect: (path) => redirects.push(path),
    schedule: (run, delay) => {
      const id = ++timerId;
      timers.set(id, { run, delay });
      return () => { timers.delete(id); };
    },
    ...options
  });
  function reconnect() {
    const next = timers.entries().next().value;
    assert.ok(next);
    timers.delete(next[0]);
    next[1].run();
    return next[1].delay;
  }
  return { stream, sources, timers, view: () => views.at(-1), redirects, reconnect };
}

it('pause closes the source, preserves the snapshot, and ignores stale frames', () => {
  const { stream, sources, view } = streamHarness();
  sources[0].send(snapshot);
  const last = view()?.snapshot;
  assert.deepEqual(last, snapshot);
  stream.pause();
  assert.equal(view()?.status, 'paused');
  assert.equal(sources[0].closed, true);
  sources[0].send({ ...snapshot, serverTimeMs: 2000 });
  assert.equal(view()?.snapshot, last);
  stream.resume();
  assert.equal(view()?.snapshot, last);
  sources[1].send({ ...snapshot, serverTimeMs: 3000 });
  assert.equal(view()?.snapshot?.serverTimeMs, 3000);
  stream.dispose();
  assert.equal(sources[1].closed, true);
});

it('reduced motion starts paused with no connection until resume', () => {
  const { stream, sources, view } = streamHarness({ prefersReducedMotion: () => true });
  assert.equal(view()?.status, 'paused');
  assert.equal(sources.length, 0);
  stream.resume();
  assert.equal(sources.length, 1);
  stream.dispose();
});

it('malformed frames surface an error without replacing the last snapshot', () => {
  const { stream, sources, view } = streamHarness();
  sources[0].send(snapshot);
  const last = view()?.snapshot;
  sources[0].onmessage?.({ data: 'invalid JSON' });
  assert.ok(view()?.error);
  sources[0].send({ ...snapshot, activeRequests: [null] });
  assert.ok(view()?.error);
  assert.equal(view()?.snapshot, last);
  sources[0].send(snapshot);
  assert.equal(view()?.error, null);
  stream.dispose();
});

it('disconnect backs off with a cap, resets on a valid snapshot, and cancels on pause', async () => {
  const { stream, sources, timers, redirects, reconnect, view } = streamHarness();
  for (const delay of [1000, 2000, 4000, 8000, 16000, 30000, 30000]) {
    sources.at(-1)?.onerror?.();
    await new Promise((resolve) => setTimeout(resolve, 0));
    assert.equal(sources.at(-1)?.closed, true);
    assert.equal(view()?.status, 'reconnecting');
    assert.ok(view()?.error);
    assert.equal(reconnect(), delay);
  }
  sources.at(-1)?.send(snapshot);
  sources.at(-1)?.onerror?.();
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal([...timers.values()][0]?.delay, 1000);
  assert.deepEqual(redirects, []);
  stream.pause();
  assert.equal(timers.size, 0);
  stream.dispose();
});

it('opaque SSE errors redirect only for a confirmed denied session and never after disposal', async () => {
  const denied = streamHarness({ checkSession: async () => 'denied' });
  denied.sources[0].onerror?.();
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.deepEqual(denied.redirects, ['/dashboard/login']);
  assert.equal(denied.view()?.status, 'denied');
  assert.equal(denied.timers.size, 0);
  denied.stream.resume();
  assert.equal(denied.sources.length, 1);
  denied.stream.dispose();

  const unavailable = streamHarness({ checkSession: async () => 'unavailable' });
  unavailable.sources[0].onerror?.();
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.deepEqual(unavailable.redirects, []);
  assert.equal(unavailable.timers.size, 1);
  unavailable.stream.dispose();
  assert.equal(unavailable.timers.size, 0);

  const disposed = streamHarness({ checkSession: async () => 'denied' });
  disposed.sources[0].onerror?.();
  disposed.stream.dispose();
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.deepEqual(disposed.redirects, []);
  assert.equal(disposed.timers.size, 0);
});

it('renders chart gaps as separate stepped segments instead of interpolating zeros', async () => {
  const { steppedPathWithGaps } = await import('../src/features/live-monitoring/logic/monitoring-pure.ts');
  assert.deepEqual(
    steppedPathWithGaps([{ x: 0, y: 10 }, null, { x: 20, y: 4 }, { x: 30, y: 8 }]),
    ['M 0.0 10.0', 'M 20.0 4.0 H 30.0 V 8.0']
  );
});

it('applies bucketGaps tail-aligned and builds separate area/spark segments across gaps', async () => {
  const {
    applyBucketGaps,
    smoothPathsWithGaps,
    steppedAreaPathsWithGaps
  } = await import('../src/features/live-monitoring/logic/monitoring-pure.ts');
  assert.deepEqual(applyBucketGaps([1, 0, 2, 3], [false, true, false, false]), [1, null, 2, 3]);
  assert.deepEqual(applyBucketGaps([0, 2, 3], [false, true, false, false]), [null, 2, 3]);
  assert.deepEqual(applyBucketGaps([1, 2], []), [1, 2]);
  assert.deepEqual(
    steppedAreaPathsWithGaps([{ x: 0, y: 10 }, { x: 10, y: 5 }, null, { x: 30, y: 8 }, { x: 40, y: 2 }], 20),
    [
      'M 0.0 10.0 H 10.0 V 5.0 V 20.0 H 0.0 Z',
      'M 30.0 8.0 H 40.0 V 2.0 V 20.0 H 30.0 Z'
    ]
  );
  const smoothSegments = smoothPathsWithGaps([{ x: 0, y: 10 }, { x: 10, y: 5 }, null, { x: 30, y: 8 }], 20, 0);
  assert.equal(smoothSegments.length, 2);
  assert.ok(smoothSegments[0].startsWith('M 0.0 10.0'));
  assert.equal(smoothSegments[1], 'M 30.0 8.0');
});

it('error stages show the status and a known reason, without echoing unknown codes', () => {
  const detail = (extra: object) => formatStageDetail({ stage: 'error', ...extra });
  assert.equal(detail({ status: 504, reason: 'idle_timeout' }), '504 · Upstream stopped sending data');
  assert.equal(detail({ status: 502, reason: 'upstream_disconnected' }), '502 · Upstream closed the stream early');
  assert.equal(detail({ status: 502, reason: 'response_too_large' }), '502 · Upstream response too large');
  assert.equal(detail({ status: 502, reason: 'upstream_error' }), '502 · Upstream reported an error');
  assert.equal(detail({ status: 502, reason: 'invalid_stream' }), '502 · Upstream sent an invalid response');
  assert.equal(detail({ status: 400 }), '400');
  assert.equal(detail({ status: 502, reason: 'brand_new_code' }), '502 · Request failed');
  assert.equal(detail({ reason: 'toString' }), 'Request failed');
  assert.equal(detail({}), 'Gateway');
});

it('non-error stages keep their provider and warning text', () => {
  assert.equal(formatStageDetail({ stage: 'completed' }), 'Gateway');
  assert.equal(formatStageDetail({ stage: 'cancelled' }), 'Gateway');
  assert.equal(formatStageDetail({ stage: 'attempt', provider: 'openai', warning: { upstreamStatus: 429 } }), 'openai · HTTP 429');
  assert.equal(formatStageDetail({ stage: 'fallback', reason: 'transport' }), 'Gateway · transport');
});

it('manual reconnect cancels pending backoff, resets retry delay, resumes from pause, and ignores disposed streams', async () => {
  const { stream, sources, timers, view } = streamHarness();
  sources[0].onerror?.();
  await new Promise((resolve) => setTimeout(resolve, 0));
  sources[0].onerror?.();
  assert.equal(timers.size, 1);
  assert.equal(view()?.status, 'reconnecting');

  stream.reconnect();
  assert.equal(timers.size, 0);
  assert.equal(sources.length, 2);
  assert.equal(view()?.status, 'connecting');
  assert.equal(view()?.error, null);

  // Next failure after manual reconnect starts from 1000ms again
  sources[1].onerror?.();
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal([...timers.values()][0]?.delay, 1000);

  // Works when paused
  stream.pause();
  assert.equal(view()?.status, 'paused');
  stream.reconnect();
  assert.equal(sources.length, 3);
  assert.equal(view()?.status, 'connecting');
  assert.equal(view()?.error, null);

  // No-op after dispose
  stream.dispose();
  stream.reconnect();
  assert.equal(sources.length, 3);
});

it('manual reconnect ignores a stale pending checkSession from an earlier error', async () => {
  let resolveSession: ((value: 'authenticated') => void) | undefined;
  const { stream, sources, timers, view } = streamHarness({
    checkSession: () => new Promise((resolve) => { resolveSession = resolve; })
  });

  sources[0].onerror?.();
  stream.reconnect();
  assert.equal(view()?.status, 'connecting');
  assert.equal(view()?.error, null);
  assert.equal(sources.length, 2);

  resolveSession?.('authenticated');
  await new Promise((resolve) => setTimeout(resolve, 0));
  assert.equal(view()?.status, 'connecting');
  assert.equal(timers.size, 0);
  stream.dispose();
});
