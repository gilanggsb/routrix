import type { PrivacyAction, PrivacyCustomRule } from '../../settings/logic/privacy-types.ts';
import type { PrivacyControls } from '../../settings/logic/privacy-controls.ts';
import type { RuleActionRow } from '../../settings/logic/privacy-actions.ts';
import { customRuleFindingKey } from '../../settings/logic/privacy-rules-io.ts';

export type RuleSource = 'builtin' | 'catalog' | 'custom' | 'unknown';

/** What a rule does: follow its data type, be off, or have its own action. */
export type RuleChoice = 'default' | 'off' | PrivacyAction;

export const SOURCE_LABELS: Record<RuleSource, string> = {
  builtin: 'Built-in',
  catalog: 'Catalog',
  custom: 'Custom',
  unknown: 'Unknown rule'
};

/** One table row. `key` is the id used in disabledRules, ruleActions and findings. */
export interface RuleListItem {
  key: string;
  /** Shown name. A custom rule shows its own id, its key is `custom-<id>`. */
  name: string;
  category: string;
  source: RuleSource;
  locked: boolean;
  /** The draft rule, for Edit and Delete. Only on custom rules. */
  custom?: PrivacyCustomRule;
}

export interface RuleFilter {
  query: string;
  category: string;
  changedOnly: boolean;
}

export const EMPTY_RULE_FILTER: RuleFilter = { query: '', category: '', changedOnly: false };

export interface ServerRule {
  id: string;
  category: string;
  source: 'builtin' | 'catalog' | 'custom';
  locked: boolean;
}

function sourceOfKey(key: string): RuleSource {
  return key.startsWith('catalog-') ? 'catalog' : 'unknown';
}

/**
 * Every rule for the table: the draft custom rules first, then the server list (saved custom
 * rules left out, the drafts replace them), then ids that have their own action but are not
 * in the list, so a stale entry can still be cleared.
 */
export function mergeRuleList(
  server: readonly ServerRule[],
  custom: readonly PrivacyCustomRule[],
  ownKeys: readonly string[]
): RuleListItem[] {
  const out: RuleListItem[] = custom.map((rule) => ({
    key: customRuleFindingKey(rule.id),
    name: rule.id,
    category: rule.category,
    source: 'custom',
    locked: false,
    custom: rule
  }));
  const known = new Set(out.map((item) => item.key));
  for (const rule of server) {
    if (rule.source === 'custom') continue;
    known.add(rule.id);
    out.push({ key: rule.id, name: rule.id, category: rule.category, source: rule.source, locked: rule.locked });
  }
  for (const key of ownKeys) {
    if (known.has(key)) continue;
    known.add(key);
    out.push({ key, name: key, category: '', source: sourceOfKey(key), locked: false });
  }
  return out;
}

export function choiceOf(
  key: string,
  disabled: ReadonlySet<string>,
  actions: ReadonlyMap<string, PrivacyAction>
): RuleChoice {
  if (disabled.has(key)) return 'off';
  return actions.get(key) ?? 'default';
}

/** Rules whose choice is not `default`, and how many of the list that is. */
export function countChanged(items: readonly RuleListItem[], choice: (key: string) => RuleChoice): number {
  let count = 0;
  for (const item of items) if (choice(item.key) !== 'default') count += 1;
  return count;
}

export function filterRules(
  items: readonly RuleListItem[],
  filter: RuleFilter,
  choice: (key: string) => RuleChoice
): RuleListItem[] {
  const query = filter.query.trim().toLowerCase();
  return items.filter(
    (item) =>
      (!query || item.name.toLowerCase().includes(query)) &&
      (!filter.category || item.category === filter.category) &&
      (!filter.changedOnly || choice(item.key) !== 'default')
  );
}

/**
 * Set one rule to a choice. Off goes to disabledRules, an action goes to ruleActions,
 * default removes both. Other entries are kept. A locked rule cannot be turned off.
 */
export function applyRuleChoice(
  controls: PrivacyControls,
  rows: readonly RuleActionRow[],
  key: string,
  choice: RuleChoice
): { controls: PrivacyControls; rows: RuleActionRow[] } {
  const next: PrivacyControls = {
    disabledRules: controls.disabledRules.filter((id) => id !== key),
    allowlist: { literals: [...controls.allowlist.literals], regex: [...controls.allowlist.regex] }
  };
  const nextRows = rows.filter((row) => row.id.trim() !== key).map((row) => ({ ...row }));
  if (choice === 'off') next.disabledRules.push(key);
  else if (choice !== 'default') nextRows.push({ id: key, action: choice });
  return { controls: next, rows: nextRows };
}

/** 7-day findings for a rule key. `counts` is null when the findings fetch failed or has not run. */
export function findingCountText(counts: Readonly<Record<string, number>> | null, key: string): string {
  if (counts === null) return '—';
  const count = counts[key];
  return typeof count === 'number' && Number.isFinite(count) ? String(count) : '0';
}

export interface Page<T> {
  rows: T[];
  /** 1-based page actually shown, after clamping. */
  page: number;
  pages: number;
  /** 1-based index of the first and last row shown; both 0 when there are no rows. */
  from: number;
  to: number;
  total: number;
}

/** One page of rows. A page past either end is clamped, so a shrinking list never shows an empty page. */
export function paginate<T>(rows: readonly T[], page: number, size: number): Page<T> {
  const total = rows.length;
  const pages = Math.max(1, Math.ceil(total / size));
  const current = Math.min(Math.max(1, Math.floor(page) || 1), pages);
  const start = (current - 1) * size;
  const shown = rows.slice(start, start + size);
  return { rows: shown, page: current, pages, from: total ? start + 1 : 0, to: start + shown.length, total };
}
