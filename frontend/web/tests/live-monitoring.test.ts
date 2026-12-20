import assert from 'node:assert/strict';
import { it } from 'node:test';
import {
  formatBytes,
  formatClockTime,
  formatContextWindowMax,
  formatDuration,
  matchesFilters,
  smoothPath,
  steppedPath
} from '../src/features/live-monitoring/logic/monitoring-pure.ts';
import type { MonitoringRequest, MonitoringSnapshot } from '../src/features/live-monitoring/logic/types.ts';
import { createMonitoringStream } from '../src/features/live-monitoring/services/monitoring-stream.ts';
import { API_ROUTES } from '../src/lib/routes.ts';

const request: MonitoringRequest = {
  id: 42,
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
