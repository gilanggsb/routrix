import type { PrivacyCustomRule } from './privacy-types.ts';
import { CUSTOM_RULE_LIMITS } from './privacy-types.ts';
import { validateCustomRule, validateCustomRuleList } from './privacy-rules.ts';

/** An import file bigger than this is refused before it is parsed. */
export const MAX_IMPORT_BYTES = 256 * 1024;
const MAX_REPORTED_ERRORS = 10;

export type RulesImportResult =
  | { ok: true; rules: PrivacyCustomRule[] }
  | { ok: false; errors: string[] };

/** Export file text: the current custom rules only, nothing else from the policy. */
export function exportRulesJson(rules: readonly PrivacyCustomRule[]): string {
  const clean = rules.map((r) => ({
    id: r.id,
    keywords: [...r.keywords],
    regex: r.regex,
    category: r.category,
    enabled: r.enabled
  }));
  return `${JSON.stringify({ customRules: clean }, null, 2)}\n`;
}

export function exportRulesFileName(now: Date = new Date()): string {
  return `routrix-custom-rules-${now.toISOString().slice(0, 10)}.json`;
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** Shape check of one entry. Messages name the field, never the value. */
function ruleFromEntry(entry: unknown): PrivacyCustomRule | string {
  if (!isObject(entry)) return 'Must be an object.';
  const { id, keywords, regex, category, enabled } = entry;
  if (typeof id !== 'string') return 'Field "id" must be text.';
  if (!Array.isArray(keywords) || keywords.some((k) => typeof k !== 'string')) {
    return 'Field "keywords" must be a list of text.';
  }
  if (typeof regex !== 'string') return 'Field "regex" must be text.';
  if (typeof category !== 'string') return 'Field "category" must be text.';
  if (enabled !== undefined && typeof enabled !== 'boolean') {
    return 'Field "enabled" must be true or false.';
  }
  return {
    id: id.trim(),
    keywords: keywords as string[],
    regex,
    category: category as PrivacyCustomRule['category'],
    enabled: enabled ?? true
  };
}

function entriesOf(parsed: unknown): unknown[] | null {
  if (Array.isArray(parsed)) return parsed;
  if (isObject(parsed) && Array.isArray(parsed.customRules)) return parsed.customRules;
  return null;
}

/**
 * Check an import file before it replaces the draft rules. Accepts the export format
 * (`{ "customRules": [...] }`) or a bare list. Errors are per rule by position and never
 * repeat file content. The server still validates on save (regex syntax).
 */
export function parseRulesImport(text: string): RulesImportResult {
  if (new TextEncoder().encode(text).length > MAX_IMPORT_BYTES) {
    return { ok: false, errors: ['File is too large to import.'] };
  }
  let parsed: unknown;
  try {
    parsed = JSON.parse(text);
  } catch {
    return { ok: false, errors: ['File is not valid JSON.'] };
  }
  const entries = entriesOf(parsed);
  if (entries === null) {
    return { ok: false, errors: ['Expected a "customRules" list.'] };
  }
  if (entries.length > CUSTOM_RULE_LIMITS.maxRules) {
    return { ok: false, errors: ['At most 50 custom rules.'] };
  }
  const rules: PrivacyCustomRule[] = [];
  const errors: string[] = [];
  entries.forEach((entry, index) => {
    const rule = ruleFromEntry(entry);
    if (typeof rule === 'string') {
      errors.push(`Rule ${index + 1}: ${rule}`);
      return;
    }
    rules.push(rule);
    const message = validateCustomRule(rule, []);
    if (message) errors.push(`Rule ${index + 1}: ${message}`);
  });
  if (errors.length === 0) {
    const problem = validateCustomRuleList(rules);
    if (problem) errors.push(problem.message);
  }
  if (errors.length > 0) return { ok: false, errors: errors.slice(0, MAX_REPORTED_ERRORS) };
  return { ok: true, rules };
}

/** Findings key of a custom rule in the rollup is `custom-<id>`. */
export function customRuleFindingKey(ruleId: string): string {
  return `custom-${ruleId}`;
}

/** 7-day count text for one rule. `counts` is null when the findings fetch failed. */
export function ruleFindingCountText(
  counts: Readonly<Record<string, number>> | null,
  ruleId: string
): string {
  if (counts === null) return '—';
  const count = counts[customRuleFindingKey(ruleId)];
  return typeof count === 'number' && Number.isFinite(count) ? String(count) : '0';
}
