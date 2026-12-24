import { CUSTOM_RULE_LIMITS, PRIVACY_CATEGORY_META } from '../../settings/logic/privacy-types.ts';
import { escapeRegex, idFromPrefix, type CustomRuleDraft } from '../../settings/logic/privacy-rules.ts';

export type FindingsDays = 7 | 30 | 90;
export const FINDINGS_RANGES: readonly FindingsDays[] = [7, 30, 90];
export const TOP_RULES_SHOWN = 8;
export const NO_KEY_LABEL = 'No key / Local Chat';

/** Counts split by action. Loose input: any field may be missing. */
export interface SplitInput {
  total?: number;
  blocked?: number;
  redacted?: number;
  logOnly?: number;
}

export interface Split {
  total: number;
  blocked: number;
  redacted: number;
  logOnly: number;
}

/** Percent widths of the three action segments inside one bar. They sum to 100 (or 0). */
export interface Segments {
  blocked: number;
  redacted: number;
  logOnly: number;
}

export interface BarRow {
  key: string;
  label: string;
  total: number;
  split: Split;
  /** Bar length as percent of the largest row in the list. */
  widthPct: number;
  segments: Segments;
  /** Text for screen readers. */
  summary: string;
  deleted?: boolean;
  /** Rule category. Set on rule rows only. */
  category?: string;
}

function n(value: unknown): number {
  return typeof value === 'number' && Number.isFinite(value) && value > 0 ? value : 0;
}

export function toSplit(input: SplitInput | null | undefined): Split {
  const blocked = n(input?.blocked);
  const redacted = n(input?.redacted);
  const logOnly = n(input?.logOnly);
  const total = n(input?.total) || blocked + redacted + logOnly;
  return { total, blocked, redacted, logOnly };
}

export function segmentsOf(split: Split): Segments {
  const sum = split.blocked + split.redacted + split.logOnly;
  if (sum === 0) return { blocked: 0, redacted: 0, logOnly: 0 };
  return {
    blocked: (split.blocked / sum) * 100,
    redacted: (split.redacted / sum) * 100,
    logOnly: (split.logOnly / sum) * 100
  };
}

/** Length as percent of the maximum, rounded to 0.1. Zero max gives 0. */
export function scalePct(value: number, max: number): number {
  if (max <= 0 || value <= 0) return 0;
  return Math.round(Math.min(100, (value / max) * 100) * 10) / 10;
}

export function summarizeSplit(label: string, split: Split): string {
  if (split.total === 0) return `${label}: 0 findings`;
  const parts: string[] = [];
  if (split.blocked) parts.push(`${split.blocked} blocked`);
  if (split.redacted) parts.push(`${split.redacted} redacted`);
  if (split.logOnly) parts.push(`${split.logOnly} log only`);
  return `${label}: ${parts.join(', ')}`;
}

function buildRows(
  items: ReadonlyArray<{ key: string; label: string; split: Split; deleted?: boolean; category?: string }>
): BarRow[] {
  const max = items.reduce((m, item) => Math.max(m, item.split.total), 0);
  return items.map((item) => ({
    key: item.key,
    label: item.label,
    total: item.split.total,
    split: item.split,
    widthPct: scalePct(item.split.total, max),
    segments: segmentsOf(item.split),
    summary: summarizeSplit(item.label, item.split),
    deleted: item.deleted,
    category: item.category
  }));
}

/** Every fixed category appears. Missing ones are zero. Highest first, ties keep list order. */
export function categoryRows(
  byCategory: ReadonlyArray<SplitInput & { category?: string }> | null | undefined
): BarRow[] {
  const found = new Map<string, Split>();
  for (const item of byCategory ?? []) {
    if (item.category) found.set(item.category, toSplit(item));
  }
  const items = PRIVACY_CATEGORY_META.map((meta) => ({
    key: meta.id,
    label: meta.label,
    split: found.get(meta.id) ?? toSplit(null)
  }));
  const sorted = items
    .map((item, index) => ({ item, index }))
    .sort((a, b) => b.item.split.total - a.item.split.total || a.index - b.index)
    .map((entry) => entry.item);
  return buildRows(sorted);
}

/** Top rules, highest first, cut to `limit`. */
export function ruleRows(
  topRules: ReadonlyArray<SplitInput & { ruleId?: string; category?: string }> | null | undefined,
  limit = TOP_RULES_SHOWN
): BarRow[] {
  const items = (topRules ?? [])
    .filter((rule) => !!rule.ruleId)
    .map((rule) => ({
      key: rule.ruleId as string,
      label: rule.ruleId as string,
      split: toSplit(rule),
      category: rule.category
    }))
    .sort((a, b) => b.split.total - a.split.total)
    .slice(0, limit);
  return buildRows(items);
}

function keyLabel(item: { apiKeyId?: string | null; name?: string; deleted?: boolean }): string {
  if (item.apiKeyId == null) return NO_KEY_LABEL;
  const name = item.name || 'Unnamed key';
  return item.deleted && !/deleted/i.test(name) ? `${name} (deleted)` : name;
}

/** API keys, highest first. A null key id gets the Local Chat label. */
export function apiKeyRows(
  byApiKey:
    | ReadonlyArray<SplitInput & { apiKeyId?: string | null; name?: string; deleted?: boolean }>
    | null
    | undefined,
  limit = 20
): BarRow[] {
  const items = (byApiKey ?? [])
    .map((item, index) => ({
      key: item.apiKeyId ?? `none-${index}`,
      label: keyLabel(item),
      split: toSplit(item),
      deleted: item.deleted === true
    }))
    .sort((a, b) => b.split.total - a.split.total)
    .slice(0, limit);
  return buildRows(items);
}

export interface DayColumn {
  day: string;
  split: Split;
  /** Column height as percent of the busiest day. */
  heightPct: number;
  segments: Segments;
  summary: string;
}

/** One column per day of the window, in order. Missing split fields are zero. */
export function dailyColumns(
  daily: ReadonlyArray<SplitInput & { day?: string }> | null | undefined
): DayColumn[] {
  const days = (daily ?? []).filter((d) => !!d.day);
  const splits = days.map((d) => toSplit(d));
  const max = splits.reduce((m, s) => Math.max(m, s.total), 0);
  return days.map((d, i) => ({
    day: d.day as string,
    split: splits[i],
    heightPct: scalePct(splits[i].total, max),
    segments: segmentsOf(splits[i]),
    summary: summarizeSplit(d.day as string, splits[i])
  }));
}

/** True when the window holds no findings at all. */
export function isFindingsEmpty(totals: SplitInput | null | undefined): boolean {
  return toSplit(totals).total === 0;
}

export function formatCount(value: number): string {
  return new Intl.NumberFormat('en-US').format(value);
}

/** Short relative time such as "2 hours ago". Bad input gives a dash. */
export function relativeTime(iso: string | null | undefined, now: number = Date.now()): string {
  const then = iso ? Date.parse(iso) : Number.NaN;
  if (Number.isNaN(then)) return '—';
  const minutes = Math.max(0, Math.round((now - then) / 60000));
  if (minutes < 1) return 'Just now';
  if (minutes < 60) return `${minutes} min ago`;
  const hours = Math.round(minutes / 60);
  if (hours < 24) return `${hours} ${hours === 1 ? 'hour' : 'hours'} ago`;
  const days = Math.round(hours / 24);
  return `${days} ${days === 1 ? 'day' : 'days'} ago`;
}

/**
 * Draft a custom rule from a stored heuristic prefix. Only the prefix is known, so the
 * regex is the prefix plus a loose tail. Returns null when the prefix is too short.
 */
export function draftRuleFromPrefix(prefix: string): CustomRuleDraft | null {
  if (prefix.length < CUSTOM_RULE_LIMITS.minKeywordChars || /\s/.test(prefix)) return null;
  return {
    id: idFromPrefix(prefix),
    keywordsText: prefix,
    regex: `${escapeRegex(prefix)}\\S{8,64}`,
    category: 'secret',
    enabled: true
  };
}
