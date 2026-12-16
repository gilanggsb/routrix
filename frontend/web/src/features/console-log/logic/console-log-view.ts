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
