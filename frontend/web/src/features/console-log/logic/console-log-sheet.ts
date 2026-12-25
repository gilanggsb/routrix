import { extractEntryContext, type LogEntry } from './console-log.ts';
import {
  buildTimeline,
  displayRequestedModel,
  formatDuration,
  formatFullTime,
  lastWhere,
  nodeLabel,
  type RequestGroup,
  type TimelineItem
} from './console-log-view.ts';
import { requestStatusTone, type StatusTone } from './console-log-page.ts';

export interface SheetField {
  label: string;
  value: string;
}

/** Everything the side sheet shows for one request or one system line. */
export interface SheetModel {
  tone: StatusTone;
  /** Status code, `pending`, or the level of a system line. */
  statusLabel: string;
  title: string;
  /** Start time and short id, e.g. `2026-01-01 14:02:13.377 · #c40e7aa1`. */
  meta: string;
  stats: SheetField[];
  details: SheetField[];
  timeline: TimelineItem[];
  rawJson: string;
  /** API key name usable as a `key:` filter, or null when empty or it has whitespace. */
  filterKey: string | null;
}

const LEVEL_TONE: Record<LogEntry['level'], StatusTone> = { info: 'ok', warn: 'warn', error: 'error' };

function field(label: string, value: string | null | undefined): SheetField[] {
  return value ? [{ label, value }] : [];
}

function filterableKey(name: string): string | null {
  return name && !/\s/.test(name) ? name : null;
}

function buildSheet(
  lines: LogEntry[],
  head: Pick<SheetModel, 'tone' | 'statusLabel' | 'title'> & { idLabel: string },
  summary: { latencyMs: number | null; model: string; node: string; apiKey: string }
): SheetModel {
  const first = lines[0];
  const latest = lines[lines.length - 1];
  const context = lines.map(extractEntryContext);
  const category = lastWhere(context, (c) => c.category);
  const requested = lastWhere(lines, displayRequestedModel);
  const providerId = lastWhere(lines, (e) => e.provider);
  const none = '-';
  return {
    tone: head.tone,
    statusLabel: head.statusLabel,
    title: head.title,
    meta: head.idLabel ? `${formatFullTime(first.ts)} · ${head.idLabel}` : formatFullTime(first.ts),
    stats: [
      { label: 'Latency', value: summary.latencyMs === null ? none : formatDuration(summary.latencyMs) },
      { label: 'Model', value: summary.model || none },
      { label: 'Node', value: summary.node || none }
    ],
    details: [
      ...field('API key', summary.apiKey),
      ...field('Requested model', requested),
      ...field('Category', category),
      ...field('Node ID', providerId)
    ],
    timeline: buildTimeline(lines, latest),
    rawJson: JSON.stringify(lines, null, 2),
    filterKey: filterableKey(summary.apiKey)
  };
}

/** Sheet content for a request: all its lines on the timeline. */
export function requestSheet(group: RequestGroup): SheetModel {
  return buildSheet(
    group.lines,
    {
      tone: requestStatusTone(group.status),
      statusLabel: group.status === null ? 'pending' : String(group.status),
      title: group.title,
      idLabel: `#${group.id.slice(0, 8)}`
    },
    group
  );
}

/** Sheet content for a system line: a single-line timeline. */
export function systemSheet(entry: LogEntry): SheetModel {
  return buildSheet(
    [entry],
    { tone: LEVEL_TONE[entry.level], statusLabel: entry.level, title: entry.message, idLabel: '' },
    {
      latencyMs: entry.duration_ms ?? null,
      model: entry.model ?? '',
      node: nodeLabel(entry),
      apiKey: entry.api_key_name ?? ''
    }
  );
}
