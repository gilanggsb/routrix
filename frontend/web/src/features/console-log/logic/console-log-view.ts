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

export type MetaChipKind = 'node' | 'model' | 'status' | 'duration';

export interface MetaChip {
  kind: MetaChipKind;
  text: string;
  /** Full provider id; only set on the node chip, shown as a tooltip. */
  title?: string;
  tone?: 'ok' | 'warn' | 'error';
}

const UUID_PREFIX_RE = /([0-9a-f]{8})-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

/** First 8 chars of the UUID inside a provider id, else the first 8 chars of the id. */
export function shortProviderId(id: string): string {
  const match = UUID_PREFIX_RE.exec(id);
  return (match ? match[1] : id).slice(0, 8);
}

/** Compact duration: `949ms`, `1.5s`. */
export function formatDuration(ms: number): string {
  return ms < 1000 ? `${Math.round(ms)}ms` : `${(ms / 1000).toFixed(1)}s`;
}

/** Node name, or the short id when the name is empty. Never the full id. */
export function nodeLabel(entry: LogEntry): string {
  const name = entry.provider_name?.trim();
  if (name) return name;
  return entry.provider ? shortProviderId(entry.provider) : '';
}

function statusTone(status: number): MetaChip['tone'] {
  if (status >= 500) return 'error';
  if (status >= 400) return 'warn';
  return 'ok';
}

/**
 * Meta chips (node, model, status, duration) for one entry. A chip is left out
 * when its text already appears in the message, so nothing is shown twice.
 */
export function entryMetaChips(entry: LogEntry): MetaChip[] {
  const chips: MetaChip[] = [];
  const add = (chip: MetaChip) => {
    if (!entry.message.includes(chip.text)) chips.push(chip);
  };
  const node = nodeLabel(entry);
  if (node) {
    add({ kind: 'node', text: node, ...(entry.provider ? { title: entry.provider } : {}) });
  }
  if (entry.model) add({ kind: 'model', text: entry.model });
  if (typeof entry.status === 'number') {
    add({ kind: 'status', text: String(entry.status), tone: statusTone(entry.status) });
  }
  if (typeof entry.duration_ms === 'number') {
    add({ kind: 'duration', text: formatDuration(entry.duration_ms) });
  }
  return chips;
}

/** Plain-text line for copy: `time LEVEL  source  message  chips  [request_id]`. */
export function formatEntryLine(entry: LogEntry): string {
  const head = `${formatLogTime(entry.ts)} ${entry.level.toUpperCase().padEnd(5)}`;
  const chips = entryMetaChips(entry).map((c) => c.text);
  const rest = [
    entry.message,
    chips.length > 0 ? chips.join(' · ') : '',
    entry.request_id ? `[${entry.request_id}]` : ''
  ].filter(Boolean);
  return [`${head} ${entry.source}`, ...rest].join('  ');
}

/** Text of all given entries, one per line. */
export function formatEntriesText(entries: ReadonlyArray<LogEntry>): string {
  return entries.map(formatEntryLine).join('\n');
}

export interface TimelineItem {
  seq: number;
  /** Offset from the first entry of the request, e.g. `+0ms`, `+949ms`, `+1.5s`. */
  offset: string;
  level: LogEntry['level'];
  message: string;
  selected: boolean;
}

/** Offset label from a millisecond delta. Negative or invalid values show as `+0ms`. */
export function formatOffset(ms: number): string {
  const safe = Number.isFinite(ms) && ms > 0 ? ms : 0;
  return `+${formatDuration(safe)}`;
}

/**
 * Entries that share the selected entry's request_id, sorted by seq, with the
 * offset from the first one. An entry without request_id yields only itself.
 */
export function buildTimeline(
  entries: ReadonlyArray<LogEntry>,
  selected: LogEntry
): TimelineItem[] {
  const related = selected.request_id
    ? entries.filter((e) => e.request_id === selected.request_id)
    : [selected];
  const sorted = [...related].sort((a, b) => a.seq - b.seq);
  if (sorted.length === 0) sorted.push(selected);
  const base = Date.parse(sorted[0].ts);
  return sorted.map((e) => {
    const at = Date.parse(e.ts);
    const delta = Number.isNaN(base) || Number.isNaN(at) ? 0 : at - base;
    return {
      seq: e.seq,
      offset: formatOffset(delta),
      level: e.level,
      message: e.message,
      selected: e.seq === selected.seq
    };
  });
}

/** Full local date and time for the modal header. */
export function formatFullTime(ts: string): string {
  const date = new Date(ts);
  if (Number.isNaN(date.getTime())) return ts || '--';
  const pad = (n: number) => String(n).padStart(2, '0');
  const ms = String(date.getMilliseconds()).padStart(3, '0');
  return `${date.getFullYear()}-${pad(date.getMonth() + 1)}-${pad(date.getDate())} ${formatLogTime(ts)}.${ms}`;
}

/** Requested model (alias or combo) to show, or null when empty. */
export function displayRequestedModel(entry: LogEntry): string | null {
  const value = entry.requested_model?.trim();
  return value ? value : null;
}

export type FocusTarget = 'trigger' | 'chip' | 'toolbar';

/**
 * Where focus goes after the detail modal closes: the trigger row when it is
 * still listed, else the active filter chip, else the toolbar. Never the body.
 */
export function pickFocusTarget(
  triggerSeq: number | null,
  visibleSeqs: ReadonlyArray<number>,
  hasChip: boolean
): FocusTarget {
  if (triggerSeq !== null && visibleSeqs.includes(triggerSeq)) return 'trigger';
  return hasChip ? 'chip' : 'toolbar';
}

/** Concise plain text of one entry for the Copy detail action. */
export function formatDetailText(entry: LogEntry): string {
  const lines = [
    `${entry.level.toUpperCase()} ${entry.source} ${entry.ts}`.trim(),
    entry.message
  ];
  const fields: Array<[string, string | number | null | undefined]> = [
    ['request_id', entry.request_id],
    ['node', nodeLabel(entry)],
    ['provider', entry.provider],
    ['model', entry.model],
    ['requested_model', displayRequestedModel(entry)],
    ['status', entry.status],
    ['duration', typeof entry.duration_ms === 'number' ? formatDuration(entry.duration_ms) : null]
  ];
  for (const [key, value] of fields) {
    if (value !== null && value !== undefined && value !== '') lines.push(`${key}: ${value}`);
  }
  if (entry.detail) lines.push('', 'detail:', entry.detail);
  return lines.join('\n');
}

export type ConsoleErrorSource = 'load' | 'action';

export interface ActiveConsoleError {
  source: ConsoleErrorSource;
  message: string;
}

/** Pick the single top-level console log error (`loadError` takes priority over `actionError`). */
export function pickConsoleError(loadError: string, actionError: string): ActiveConsoleError | null {
  if (loadError) return { source: 'load', message: loadError };
  if (actionError) return { source: 'action', message: actionError };
  return null;
}

/** Clear only the dismissed source when its message still matches so newer errors survive. */
export function dismissConsoleError(
  current: { loadError: string; actionError: string },
  dismissed: ActiveConsoleError | null
): { loadError: string; actionError: string } {
  if (!dismissed) return current;
  if (dismissed.source === 'load' && current.loadError === dismissed.message) {
    return { ...current, loadError: '' };
  }
  if (dismissed.source === 'action' && current.actionError === dismissed.message) {
    return { ...current, actionError: '' };
  }
  return current;
}

export interface RequestGroup {
  id: string;
  startedAt: string;
  /** Last status seen on any line, or null while the request is pending. */
  status: number | null;
  model: string;
  apiKey: string;
  node: string;
  latencyMs: number | null;
  /** Message of the newest line. */
  title: string;
  worstLevel: LogEntry['level'];
  /** Lines of the request, oldest first. */
  lines: LogEntry[];
}

const LEVEL_RANK: Record<LogEntry['level'], number> = { info: 0, warn: 1, error: 2 };

function lastWhere<T>(lines: ReadonlyArray<LogEntry>, pick: (e: LogEntry) => T | null | undefined): T | null {
  for (let i = lines.length - 1; i >= 0; i--) {
    const value = pick(lines[i]);
    if (value !== null && value !== undefined && value !== '') return value;
  }
  return null;
}

function buildGroup(id: string, lines: LogEntry[]): RequestGroup {
  lines.sort((a, b) => a.seq - b.seq);
  const worst = lines.reduce<LogEntry['level']>(
    (acc, e) => (LEVEL_RANK[e.level] > LEVEL_RANK[acc] ? e.level : acc),
    'info'
  );
  return {
    id,
    startedAt: lines[0].ts,
    status: lastWhere(lines, (e) => e.status),
    model: lastWhere(lines, (e) => e.model) ?? '',
    apiKey: lastWhere(lines, (e) => e.api_key_name) ?? '',
    node: lastWhere(lines, nodeLabel) ?? '',
    latencyMs: lastWhere(lines, (e) => e.duration_ms),
    title: lines[lines.length - 1].message,
    worstLevel: worst,
    lines
  };
}

/** Group entries that carry a request_id into requests, newest first. */
export function groupRequests(entries: ReadonlyArray<LogEntry>): RequestGroup[] {
  const byId = new Map<string, LogEntry[]>();
  for (const entry of entries) {
    if (!entry.request_id) continue;
    const list = byId.get(entry.request_id);
    if (list) list.push(entry);
    else byId.set(entry.request_id, [entry]);
  }
  const groups = [...byId].map(([id, lines]) => buildGroup(id, lines));
  const newestSeq = (g: RequestGroup) => g.lines[g.lines.length - 1].seq;
  return groups.sort((a, b) => newestSeq(b) - newestSeq(a));
}

/** Entries without a request_id, newest first. */
export function systemEntries(entries: ReadonlyArray<LogEntry>): LogEntry[] {
  return entries.filter((e) => !e.request_id).sort((a, b) => b.seq - a.seq);
}

export type QueryKey = 'status' | 'model' | 'key' | 'level';

export interface QueryToken {
  key: QueryKey;
  value: string;
}

export interface ParsedQuery {
  tokens: QueryToken[];
  free: string;
}

const QUERY_KEYS: ReadonlySet<string> = new Set<QueryKey>(['status', 'model', 'key', 'level']);

/** Split search text into `key:value` tokens and free text. Unknown keys stay free text. */
export function parseQuery(text: string): ParsedQuery {
  const tokens: QueryToken[] = [];
  const free: string[] = [];
  for (const word of text.trim().split(/\s+/)) {
    if (!word) continue;
    const colon = word.indexOf(':');
    const key = word.slice(0, colon).toLowerCase();
    const value = word.slice(colon + 1);
    if (colon > 0 && value && QUERY_KEYS.has(key)) tokens.push({ key: key as QueryKey, value });
    else free.push(word);
  }
  return { tokens, free: free.join(' ') };
}

function matchesStatus(status: number | null, value: string): boolean {
  if (status === null) return value.toLowerCase() === 'pending';
  const v = value.toLowerCase();
  return /^[1-5]xx$/.test(v) ? String(status)[0] === v[0] : String(status) === v;
}

function matchesToken(group: RequestGroup, { key, value }: QueryToken): boolean {
  const needle = value.toLowerCase();
  switch (key) {
    case 'status':
      return matchesStatus(group.status, value);
    case 'model':
      return group.model.toLowerCase().includes(needle);
    case 'key':
      return group.apiKey.toLowerCase().includes(needle);
    case 'level':
      return group.lines.some((e) => e.level === needle);
  }
}

function lineHaystack(entry: LogEntry): string {
  return [entry.message, entry.operation, entry.category, entry.status, entry.detail]
    .filter((part) => part !== null && part !== undefined)
    .join(' ')
    .toLowerCase();
}

/** Keep groups that match every token and the free text (message, operation, category, status, detail). */
export function filterGroups(groups: ReadonlyArray<RequestGroup>, query: ParsedQuery): RequestGroup[] {
  const free = query.free.trim().toLowerCase();
  return groups.filter(
    (g) =>
      query.tokens.every((t) => matchesToken(g, t)) &&
      (!free || g.lines.some((e) => lineHaystack(e).includes(free)))
  );
}

export interface HistogramBucket {
  ok: number;
  warn: number;
  error: number;
}

export const HISTOGRAM_BUCKETS = 20;

const LEVEL_BUCKET_KEY: Record<LogEntry['level'], keyof HistogramBucket> = {
  info: 'ok',
  warn: 'warn',
  error: 'error'
};

/** Count lines per level in equal time slices between the oldest and newest line. */
export function buildHistogram(
  entries: ReadonlyArray<LogEntry>,
  buckets: number = HISTOGRAM_BUCKETS
): HistogramBucket[] {
  const result = Array.from({ length: buckets }, () => ({ ok: 0, warn: 0, error: 0 }));
  const timed = entries
    .map((entry) => ({ entry, at: Date.parse(entry.ts) }))
    .filter((item) => !Number.isNaN(item.at));
  if (timed.length === 0) return result;
  const times = timed.map((item) => item.at);
  const min = Math.min(...times);
  const span = Math.max(...times) - min;
  for (const { entry, at } of timed) {
    const index = span === 0 ? buckets - 1 : Math.min(buckets - 1, Math.floor(((at - min) / span) * buckets));
    result[index][LEVEL_BUCKET_KEY[entry.level]] += 1;
  }
  return result;
}
