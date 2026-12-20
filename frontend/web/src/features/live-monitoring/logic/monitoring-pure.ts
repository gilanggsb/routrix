import type { MonitoringFilter, MonitoringRequest } from './types.ts';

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
export function formatBytes(bytes: number | null): string {
  if (bytes === null || !Number.isFinite(bytes)) return 'Unknown';
  if (bytes >= 1024 * 1024) return `${(bytes / (1024 * 1024)).toFixed(2)} MB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${Math.round(Math.max(0, bytes))} B`;
}
export function formatDuration(milliseconds: number | null): string {
  if (milliseconds === null || !Number.isFinite(milliseconds)) return 'Unknown';
  return milliseconds < 1000 ? `${Math.max(0, Math.round(milliseconds))} ms` : `${(milliseconds / 1000).toFixed(1)} s`;
}
export function formatContextWindowMax(value: number | null): string { return value === null ? 'Unknown' : value.toLocaleString('en-US'); }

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
