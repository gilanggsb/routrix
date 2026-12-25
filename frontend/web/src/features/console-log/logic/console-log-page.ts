import type { LevelFilter, LogEntry } from './console-log.ts';
import { parseQuery, type ParsedQuery, type QueryToken } from './console-log-view.ts';

/** A request slower than this (ms) is highlighted in the table. */
export const SLOW_REQUEST_MS = 3000;

export type StatusTone = 'ok' | 'warn' | 'error' | 'pending';

/** Tone of a request status: 2xx/3xx ok, 4xx warn, 5xx error, null pending. */
export function requestStatusTone(status: number | null): StatusTone {
  if (status === null) return 'pending';
  if (status >= 500) return 'error';
  if (status >= 400) return 'warn';
  return 'ok';
}

export function formatQueryToken(token: QueryToken): string {
  return `${token.key}:${token.value}`;
}

/** Chips and the text still being typed, parsed as one query. */
export function buildQuery(chips: ReadonlyArray<QueryToken>, input: string): ParsedQuery {
  return parseQuery([...chips.map(formatQueryToken), input].join(' '));
}

/**
 * Move finished `key:value` tokens out of the input. Tokens are committed when the
 * input ends with a space, or when `force` is set (Enter). Otherwise the input is
 * left alone so a half-typed `status:5` is not turned into a chip.
 */
export function commitQueryInput(
  input: string,
  force: boolean
): { tokens: QueryToken[]; rest: string } {
  if (!force && !/\s$/.test(input)) return { tokens: [], rest: input };
  const { tokens, free } = parseQuery(input);
  return { tokens, rest: free };
}

/** Level named by a `level:` token, or `all` when absent or not a level. */
export function levelFromQuery(query: ParsedQuery): LevelFilter {
  const token = query.tokens.find((t) => t.key === 'level');
  const value = token?.value.toLowerCase();
  return value === 'info' || value === 'warn' || value === 'error' ? value : 'all';
}

/** Distinct request ids held back while paused that are not shown yet. */
export function countPendingRequests(
  entries: ReadonlyArray<LogEntry>,
  pending: ReadonlyArray<LogEntry>
): number {
  const shown = new Set(entries.map((e) => e.request_id).filter(Boolean));
  const waiting = new Set<string>();
  for (const entry of pending) {
    if (entry.request_id && !shown.has(entry.request_id)) waiting.add(entry.request_id);
  }
  return waiting.size;
}
