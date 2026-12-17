export type LogLevel = 'info' | 'warn' | 'error';
export type LevelFilter = 'all' | LogLevel;

export const API_KEY_FILTER_ALL = '' as const;
export const API_KEY_FILTER_NONE = '__no_key__' as const;

export interface LogEntry {
  seq: number;
  ts: string;
  level: LogLevel;
  source: string;
  message: string;
  request_id?: string | null;
  api_key_name?: string | null;
  provider?: string | null;
  provider_name?: string | null;
  model?: string | null;
  requested_model?: string | null;
  status?: number | null;
  duration_ms?: number | null;
  detail?: string | null;
}

export const CONSOLE_LOG_CLIENT_CAP = 500;

export interface LogFilters {
  level: LevelFilter;
  search: string;
  requestId: string;
  apiKey?: string;
}

/** Merge incoming rows into existing ones: dedupe by seq, sort ascending, keep the newest `cap`. */
export function mergeEntries(
  existing: LogEntry[],
  incoming: LogEntry[],
  cap: number = CONSOLE_LOG_CLIENT_CAP
): LogEntry[] {
  if (incoming.length === 0) return existing;
  const bySeq = new Map<number, LogEntry>();
  for (const entry of existing) bySeq.set(entry.seq, entry);
  for (const entry of incoming) if (!bySeq.has(entry.seq)) bySeq.set(entry.seq, entry);
  const merged = [...bySeq.values()].sort((a, b) => a.seq - b.seq);
  return merged.length > cap ? merged.slice(merged.length - cap) : merged;
}

export interface LogBuffer {
  entries: LogEntry[];
  /** Rows received while paused, merged into `entries` on resume. */
  pending: LogEntry[];
  /** Total lines the server dropped for this slow client. */
  dropped: number;
}

export function emptyLogBuffer(): LogBuffer {
  return { entries: [], pending: [], dropped: 0 };
}

/** Add incoming rows. While paused they go to `pending` so the visible list stays still. */
export function ingestEntries(
  buffer: LogBuffer,
  incoming: LogEntry[],
  paused: boolean,
  cap: number = CONSOLE_LOG_CLIENT_CAP
): LogBuffer {
  if (paused) {
    return { ...buffer, pending: mergeEntries(buffer.pending, incoming, cap) };
  }
  return { ...buffer, entries: mergeEntries(buffer.entries, incoming, cap) };
}

/** Merge buffered rows into the visible list without losing any (up to the cap). */
export function resumeBuffer(buffer: LogBuffer, cap: number = CONSOLE_LOG_CLIENT_CAP): LogBuffer {
  return { ...buffer, entries: mergeEntries(buffer.entries, buffer.pending, cap), pending: [] };
}

/** Record a `dropped` event. */
export function addDropped(buffer: LogBuffer, count: number): LogBuffer {
  return count > 0 ? { ...buffer, dropped: buffer.dropped + count } : buffer;
}

/** Apply level, API key, text search, and request_id filters. */
export function filterEntries(entries: LogEntry[], filters: LogFilters): LogEntry[] {
  const search = filters.search.trim().toLowerCase();
  const requestId = filters.requestId.trim();
  const apiKey = filters.apiKey ?? API_KEY_FILTER_ALL;
  return entries.filter((entry) => {
    if (filters.level !== 'all' && entry.level !== filters.level) return false;
    if (requestId && entry.request_id !== requestId) return false;
    if (apiKey === API_KEY_FILTER_NONE) {
      if (typeof entry.api_key_name === 'string' && entry.api_key_name.trim() !== '') return false;
    } else if (apiKey !== API_KEY_FILTER_ALL) {
      if (entry.api_key_name !== apiKey) return false;
    }
    if (search) {
      const haystack = [
        entry.message,
        entry.source,
        entry.api_key_name,
        entry.provider,
        entry.provider_name,
        entry.model,
        entry.request_id
      ]
        .filter((part): part is string => typeof part === 'string')
        .join(' ')
        .toLowerCase();
      if (!haystack.includes(search)) return false;
    }
    return true;
  });
}

/** Sorted unique non-empty API key names present in the current entries. */
export function collectApiKeyNames(entries: ReadonlyArray<LogEntry>): string[] {
  const names = new Set<string>();
  for (const entry of entries) {
    if (typeof entry.api_key_name === 'string' && entry.api_key_name.trim() !== '') {
      names.add(entry.api_key_name);
    }
  }
  return [...names].sort((a, b) => a.localeCompare(b));
}

function extractMessageToken(message: string, key: string): string | null {
  const match = new RegExp(`(?:^|\\s)${key}=([^\\s]+)`).exec(message);
  return match ? match[1] : null;
}

/** Extract safe operation (or route) and category labels from structured log messages. */
export function extractEntryContext(entry: LogEntry): {
  operation: string | null;
  category: string | null;
} {
  const operation =
    extractMessageToken(entry.message, 'operation') ?? extractMessageToken(entry.message, 'route');
  const category = extractMessageToken(entry.message, 'category');
  return { operation, category };
}

function parseNonEmptyString(value: unknown): string | null {
  return typeof value === 'string' && value.trim() ? value : null;
}

/** Parse an unknown payload into a LogEntry, or null when malformed. Unknown fields are dropped. */
export function parseLogEntry(value: unknown): LogEntry | null {
  if (!value || typeof value !== 'object') return null;
  const v = value as Record<string, unknown>;
  if (typeof v.seq !== 'number' || typeof v.message !== 'string') return null;
  if (v.level !== 'info' && v.level !== 'warn' && v.level !== 'error') return null;
  return {
    seq: v.seq,
    ts: typeof v.ts === 'string' ? v.ts : '',
    level: v.level,
    source: typeof v.source === 'string' ? v.source : '',
    message: v.message,
    request_id: typeof v.request_id === 'string' ? v.request_id : null,
    api_key_name: parseNonEmptyString(v.api_key_name),
    provider: typeof v.provider === 'string' ? v.provider : null,
    provider_name: typeof v.provider_name === 'string' ? v.provider_name : null,
    model: typeof v.model === 'string' ? v.model : null,
    requested_model: parseNonEmptyString(v.requested_model ?? v.requestedModel),
    status: typeof v.status === 'number' ? v.status : null,
    duration_ms: typeof v.duration_ms === 'number' ? v.duration_ms : null,
    detail: typeof v.detail === 'string' && v.detail ? v.detail : null
  };
}

/** Extract entries from `{ entries: [...] }`, a bare array, or a single entry. */
export function extractLogEntries(value: unknown): LogEntry[] {
  let list: unknown[];
  if (Array.isArray(value)) {
    list = value;
  } else if (
    value &&
    typeof value === 'object' &&
    Array.isArray((value as { entries?: unknown }).entries)
  ) {
    list = (value as { entries: unknown[] }).entries;
  } else {
    list = [value];
  }
  return list.map(parseLogEntry).filter((e): e is LogEntry => e !== null);
}

/** Parse a stream frame: the `{ entries }` snapshot or a single entry. */
export function parseLogFrame(data: string): LogEntry[] {
  try {
    return extractLogEntries(JSON.parse(data));
  } catch {
    return [];
  }
}

/** Parse the payload of a `dropped` event into a count. */
export function parseDroppedCount(data: string): number {
  try {
    const parsed = JSON.parse(data) as { count?: unknown };
    return typeof parsed.count === 'number' && parsed.count > 0 ? parsed.count : 0;
  } catch {
    return 0;
  }
}
