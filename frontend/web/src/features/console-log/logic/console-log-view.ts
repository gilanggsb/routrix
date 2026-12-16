import type { LogEntry } from './console-log.ts';

/** Distance from the bottom (px) that still counts as "at the bottom". */
export const AT_BOTTOM_TOLERANCE_PX = 24;

/** True when the scroll position is at (or within tolerance of) the bottom. */
export function isScrolledToBottom(
  el: { scrollTop: number; scrollHeight: number; clientHeight: number },
  tolerance: number = AT_BOTTOM_TOLERANCE_PX
): boolean {
  return el.scrollHeight - el.scrollTop - el.clientHeight <= tolerance;
}

/** Format an RFC3339 timestamp as local HH:MM:SS. Falls back to a dash. */
export function formatLogTime(ts: string): string {
  const date = new Date(ts);
  if (Number.isNaN(date.getTime())) return '--:--:--';
  const pad = (n: number) => String(n).padStart(2, '0');
  return `${pad(date.getHours())}:${pad(date.getMinutes())}:${pad(date.getSeconds())}`;
}

/** Compact metadata parts (provider/model, status, duration) for one entry. */
export function entryMetaParts(entry: LogEntry): string[] {
  const parts: string[] = [];
  const target = [entry.provider, entry.model].filter((p): p is string => !!p).join('/');
  if (target) parts.push(target);
  if (typeof entry.status === 'number') parts.push(`status ${entry.status}`);
  if (typeof entry.duration_ms === 'number') parts.push(`${entry.duration_ms}ms`);
  return parts;
}

/** Plain-text line for copy: time level source message [meta] [request_id]. */
export function formatEntryLine(entry: LogEntry): string {
  const head = `${formatLogTime(entry.ts)} ${entry.level.toUpperCase()} ${entry.source}`.trimEnd();
  const meta = entryMetaParts(entry);
  const tail = [
    meta.length > 0 ? `(${meta.join(', ')})` : '',
    entry.request_id ? `[${entry.request_id}]` : ''
  ].filter(Boolean);
  return [head, entry.message, ...tail].join(' ');
}

/** Text of all given entries, one per line. */
export function formatEntriesText(entries: ReadonlyArray<LogEntry>): string {
  return entries.map(formatEntryLine).join('\n');
}
