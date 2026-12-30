import { PRIVACY_CATEGORY_META } from './privacy-types.ts';
import { ruleSourceLabel } from './privacy-controls.ts';

export type FindingSource = 'catalog' | 'heuristic' | 'custom' | 'pii' | 'other';

export interface FindingLabel {
  /** Original report key, `<category>:<rule>`. */
  key: string;
  source: FindingSource;
  /** Human text. Unknown keys fall back to the raw key. */
  label: string;
  count: number;
}

const PII_CATEGORIES = new Set(['email', 'phone', 'nik', 'card', 'ip', 'person', 'address']);
const MAX_INLINE = 3;

function categoryLabel(category: string): string {
  return PRIVACY_CATEGORY_META.find((meta) => meta.id === category)?.label ?? category;
}

function suffix(rule: string, prefix: string): string | null {
  return rule.startsWith(prefix) && rule.length > prefix.length ? rule.slice(prefix.length) : null;
}

/** Turn a stored `<category>:<rule>` key into a source and a readable label. Never reads values. */
export function describeFindingKey(key: string, count = 1): FindingLabel {
  const sep = key.indexOf(':');
  const category = sep > 0 ? key.slice(0, sep) : '';
  const rule = sep > 0 ? key.slice(sep + 1) : key;
  const base = { key, count };
  if (suffix(rule, 'catalog-') !== null) {
    return { ...base, source: 'catalog', label: ruleSourceLabel(rule) };
  }
  const heuristic = suffix(rule, 'heuristic-');
  if (heuristic !== null) return { ...base, source: 'heuristic', label: `Heuristic · ${heuristic}` };
  const custom = suffix(rule, 'custom-');
  if (custom !== null) return { ...base, source: 'custom', label: `Custom · ${custom}` };
  if (PII_CATEGORIES.has(category)) return { ...base, source: 'pii', label: categoryLabel(category) };
  return { ...base, source: 'other', label: key };
}

export function describeFindings(findings: Record<string, number>): FindingLabel[] {
  return Object.entries(findings)
    .map(([key, count]) => describeFindingKey(key, count))
    .sort((a, b) => b.count - a.count || a.label.localeCompare(b.label));
}

/** First few labels for the table cell plus how many are hidden. */
export function inlineFindings(findings: Record<string, number>): { shown: FindingLabel[]; more: number } {
  const all = describeFindings(findings);
  return { shown: all.slice(0, MAX_INLINE), more: Math.max(0, all.length - MAX_INLINE) };
}
