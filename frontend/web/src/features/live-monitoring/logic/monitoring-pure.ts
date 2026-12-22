import { formatUserDate } from '../../../lib/datetime.ts';
import type { ContextBreakdown, MonitoringFilter, MonitoringRequest, MonitoringSnapshot, StageEvent } from './types.ts';

type Point = { x: number; y: number };
function validPoint(point: Point): boolean { return Number.isFinite(point.x) && Number.isFinite(point.y); }
function fixed(value: number): string { return value.toFixed(1); }

export function steppedPath(points: Point[]): string {
  if (points.length === 0 || !validPoint(points[0])) return '';
  let path = `M ${fixed(points[0].x)} ${fixed(points[0].y)}`;
  for (let index = 1; index < points.length; index += 1) {
    if (!validPoint(points[index])) return '';
    path += ` H ${fixed(points[index].x)} V ${fixed(points[index].y)}`;
  }
  return path;
}

/** Split unavailable samples into independent paths; never turn a gap into zero. */
export function steppedPathWithGaps(points: Array<Point | null>): string[] {
  const paths: string[] = [];
  let segment: Point[] = [];
  const flush = () => {
    if (segment.length > 0) paths.push(steppedPath(segment));
    segment = [];
  };
  for (const point of points) {
    if (!point || !validPoint(point)) flush();
    else segment.push(point);
  }
  flush();
  return paths.filter(Boolean);
}

/** Tail-align server `bucketGaps` onto counts so downtime buckets become `null` instead of `0`. */
export function applyBucketGaps(counts: number[], gaps?: boolean[]): Array<number | null> {
  if (!gaps || gaps.length === 0) return counts.map((value) => (Number.isFinite(value) ? value : null));
  const offset = gaps.length - counts.length;
  return counts.map((value, index) => {
    const gapIndex = index + offset;
    if (gapIndex >= 0 && gaps[gapIndex]) return null;
    return Number.isFinite(value) ? value : null;
  });
}

/** Build independent closed area polygons per contiguous non-gap stepped segment. */
export function steppedAreaPathsWithGaps(points: Array<Point | null>, baselineY: number): string[] {
  if (!Number.isFinite(baselineY)) return [];
  const areas: string[] = [];
  let segment: Point[] = [];
  const flush = () => {
    if (segment.length > 0) {
      const line = steppedPath(segment);
      const firstX = fixed(segment[0].x);
      areas.push(`${line} V ${fixed(baselineY)} H ${firstX} Z`);
    }
    segment = [];
  };
  for (const point of points) {
    if (!point || !validPoint(point)) flush();
    else segment.push(point);
  }
  flush();
  return areas;
}

/** Build independent smooth sparkline paths separated at null/unavailable samples. */
export function smoothPathsWithGaps(points: Array<Point | null>, baselineY: number, ceilingY: number): string[] {
  const paths: string[] = [];
  let segment: Point[] = [];
  const flush = () => {
    if (segment.length > 0) paths.push(smoothPath(segment, baselineY, ceilingY));
    segment = [];
  };
  for (const point of points) {
    if (!point || !validPoint(point)) flush();
    else segment.push(point);
  }
  flush();
  return paths.filter(Boolean);
}

export function smoothPath(points: Point[], baselineY: number, ceilingY: number): string {
  if (!Number.isFinite(baselineY) || !Number.isFinite(ceilingY) || points.some((point) => !validPoint(point))) return '';
  if (points.length === 0) return '';
  if (points.length === 1) return `M ${fixed(points[0].x)} ${fixed(points[0].y)}`;
  const clamp = (value: number) => Math.min(baselineY, Math.max(ceilingY, value));
  let path = `M ${fixed(points[0].x)} ${fixed(points[0].y)}`;
  for (let index = 0; index < points.length - 1; index += 1) {
    const p0 = points[Math.max(0, index - 1)];
    const p1 = points[index];
    const p2 = points[index + 1];
    const p3 = points[Math.min(points.length - 1, index + 2)];
    path += ` C ${fixed(p1.x + (p2.x - p0.x) / 6)} ${fixed(clamp(p1.y + (p2.y - p0.y) / 6))},`;
    path += ` ${fixed(p2.x - (p3.x - p1.x) / 6)} ${fixed(clamp(p2.y - (p3.y - p1.y) / 6))}, ${fixed(p2.x)} ${fixed(p2.y)}`;
  }
  return path;
}

export function formatClockTime(epochMs: number, includeSeconds = true): string {
  if (!Number.isFinite(epochMs)) return '';
  const date = new Date(Math.max(0, epochMs));
  const time = [date.getHours(), date.getMinutes()].map((part) => String(part).padStart(2, '0'));
  if (includeSeconds) time.push(String(date.getSeconds()).padStart(2, '0'));
  return time.join(':');
}

/** Local date and time, short enough for a request row. */
export function formatRequestStart(epochMs: number): string {
  return `${formatUserDate(new Date(epochMs).toISOString())} ${formatClockTime(epochMs)}`;
}

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes === null || bytes === undefined || !Number.isFinite(bytes)) return 'Unknown';
  if (bytes >= 1024 * 1024 * 1024) return `${(bytes / (1024 * 1024 * 1024)).toFixed(2)} GB`;
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${Math.round(Math.max(0, bytes))} B`;
}

export function formatDuration(milliseconds: number | null | undefined): string {
  if (milliseconds === null || milliseconds === undefined || !Number.isFinite(milliseconds)) return 'Unknown';
  return milliseconds < 1000 ? `${Math.max(0, Math.round(milliseconds))} ms` : `${(milliseconds / 1000).toFixed(1)} s`;
}

export function formatUptime(seconds: number | null | undefined): string {
  if (seconds === null || seconds === undefined || !Number.isFinite(seconds)) return 'Unavailable';
  const total = Math.max(0, Math.floor(seconds));
  const days = Math.floor(total / 86400);
  const hours = Math.floor((total % 86400) / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const secs = total % 60;
  if (days > 0) return `${days}d ${String(hours).padStart(2, '0')}h ${String(minutes).padStart(2, '0')}m`;
  if (hours > 0) return `${hours}h ${String(minutes).padStart(2, '0')}m`;
  return `${minutes}m ${String(secs).padStart(2, '0')}s`;
}

export function formatRate(tokensPerSecond: number | null | undefined): string {
  if (tokensPerSecond === null || tokensPerSecond === undefined || !Number.isFinite(tokensPerSecond)) return 'Unknown';
  return `${Math.round(Math.max(0, tokensPerSecond))} tok/s`;
}

export function formatThroughput(bytesPerSec: number | null | undefined): string {
  if (bytesPerSec === null || bytesPerSec === undefined || !Number.isFinite(bytesPerSec)) return 'Unavailable';
  if (bytesPerSec >= 1024 * 1024) return `${(bytesPerSec / (1024 * 1024)).toFixed(2)} MB/s`;
  if (bytesPerSec >= 1024) return `${(bytesPerSec / 1024).toFixed(1)} KB/s`;
  return `${Math.round(Math.max(0, bytesPerSec))} B/s`;
}

export function formatContextWindowMax(value: number | null): string {
  return value === null ? 'Unknown' : value.toLocaleString('en-US');
}

export function formatStageReason(value: StageEvent['warning']): string {
  if (!value) return '';
  if (typeof value === 'string') return value;
  if (typeof value.upstreamStatus === 'number') return `HTTP ${value.upstreamStatus}`;
  if ('transport' in value) return 'transport error';
  return '';
}

const FAILURE_REASONS = new Map<string, string>([
  ['idle_timeout', 'Upstream stopped sending data'],
  ['upstream_disconnected', 'Upstream closed the stream early'],
  ['response_too_large', 'Upstream response too large'],
  ['upstream_error', 'Upstream reported an error'],
  ['invalid_stream', 'Upstream sent an invalid response']
]);

/** Secondary line of a journey stage. */
export function formatStageDetail(stage: StageEvent): string {
  if (stage.stage === 'error' && (stage.status !== undefined || stage.reason !== undefined)) {
    const reason = typeof stage.reason === 'string' ? (FAILURE_REASONS.get(stage.reason) ?? 'Request failed') : undefined;
    return [stage.status, reason].filter((part) => part !== undefined).join(' · ');
  }
  const warning = formatStageReason(stage.warning ?? stage.reason);
  return `${stage.provider ?? 'Gateway'}${warning ? ` · ${warning}` : ''}`;
}

export function windowBucketCount(windowMinutes: number): number {
  return Math.max(12, Math.round(windowMinutes * 12));
}

export function windowLabel(windowMinutes: number): string {
  if (windowMinutes === 1) return '60 SECOND WINDOW';
  return `${windowMinutes} MINUTE WINDOW`;
}

export function formatAxisTicks(
  serverTimeMs: number,
  windowMinutes: number,
  tickCount = 5,
  padLeft = 36,
  plotWidth = 710
): Array<{ x: number; label: string }> {
  const safeEnd = Number.isFinite(serverTimeMs) ? Math.max(0, serverTimeMs) : 0;
  const spanMs = Math.max(1, windowMinutes) * 60_000;
  const safeTicks = Math.max(2, tickCount);
  const includeSeconds = windowMinutes <= 1;
  return Array.from({ length: safeTicks }, (_, idx) => {
    const ratio = idx / (safeTicks - 1);
    const epoch = Math.max(0, safeEnd - (1 - ratio) * spanMs);
    return {
      x: padLeft + ratio * plotWidth,
      label: formatClockTime(epoch, includeSeconds)
    };
  });
}

export interface StackedSegment {
  key: 'system' | 'history' | 'tools' | 'results' | 'input';
  label: string;
  value: number;
  percent: number;
  x: number;
  width: number;
}

const BREAKDOWN_META: Array<{ key: StackedSegment['key']; label: string }> = [
  { key: 'system', label: 'System prompt' },
  { key: 'history', label: 'History (assistant)' },
  { key: 'tools', label: 'Tool schemas' },
  { key: 'results', label: 'Tool results' },
  { key: 'input', label: 'User input' }
];

export function buildStackedSegments(breakdown: ContextBreakdown | null, totalWidth = 320): StackedSegment[] {
  const safeTotal = Math.max(0, breakdown?.total ?? 0);
  let cursor = 0;
  return BREAKDOWN_META.map(({ key, label }) => {
    const value = Math.max(0, breakdown?.[key] ?? 0);
    const ratio = safeTotal > 0 ? Math.min(1, value / safeTotal) : 0;
    const width = ratio * totalWidth;
    const segment: StackedSegment = {
      key,
      label,
      value,
      percent: Math.round(ratio * 100),
      x: cursor,
      width
    };
    cursor += width;
    return segment;
  });
}

export function formatTokensCompact(tokens: number | null | undefined): string {
  if (tokens === null || tokens === undefined || !Number.isFinite(tokens)) return '0';
  if (tokens >= 1000) return `${(tokens / 1000).toFixed(tokens >= 100_000 ? 0 : 1)}k`;
  return String(Math.round(Math.max(0, tokens)));
}

/** Active requests first, then finished ones, each with the latest start on top. */
export function newestFirst(snapshot: MonitoringSnapshot | null): MonitoringRequest[] {
  const latest = (rows: MonitoringRequest[]) =>
    [...rows].sort((a, b) => (b.startedAtMs ?? 0) - (a.startedAtMs ?? 0) || b.id - a.id);
  return snapshot ? [...latest(snapshot.activeRequests), ...latest(snapshot.recentRequests)] : [];
}

export function matchesFilters(request: MonitoringRequest, filters: MonitoringFilter): boolean {
  if (filters.provider && request.provider !== filters.provider) return false;
  if (filters.apiKeyLabel && request.apiKeyLabel !== filters.apiKeyLabel) return false;
  if (filters.status === 'loop' && (request.agentLoop === null || request.agentLoop.level === 'normal')) return false;
  if (filters.status && filters.status !== 'loop' && request.status !== filters.status && request.stage !== filters.status) return false;
  const search = filters.search?.trim().toLocaleLowerCase();
  if (!search) return true;
  const haystack = [request.id, request.model, request.provider, request.clientHint, request.apiKeyLabel]
    .filter((value) => value !== null && value !== undefined).join(' ').toLocaleLowerCase();
  return haystack.includes(search);
}
