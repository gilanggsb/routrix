import type { PrivacyCategory, PrivacyCustomRule } from './privacy-types.ts';
import { CUSTOM_RULE_LIMITS } from './privacy-types.ts';
import { isPrivacyCategory } from './privacy-config.ts';

/** Form state of the add/edit rule dialog. Keywords are one text box, one per line. */
export interface CustomRuleDraft {
  id: string;
  keywordsText: string;
  regex: string;
  category: PrivacyCategory;
  enabled: boolean;
}

export function emptyRuleDraft(): CustomRuleDraft {
  return { id: '', keywordsText: '', regex: '', category: 'secret', enabled: true };
}

export function ruleToDraft(rule: PrivacyCustomRule): CustomRuleDraft {
  return {
    id: rule.id,
    keywordsText: rule.keywords.join('\n'),
    regex: rule.regex,
    category: rule.category,
    enabled: rule.enabled
  };
}

/** Split a keyword box on new lines or commas, trimmed, empty entries dropped. */
export function parseKeywordsText(text: string): string[] {
  return text
    .split(/[\n,]/)
    .map((k) => k.trim())
    .filter((k) => k.length > 0);
}

export function draftToRule(draft: CustomRuleDraft): PrivacyCustomRule {
  return {
    id: draft.id.trim(),
    keywords: parseKeywordsText(draft.keywordsText),
    regex: draft.regex,
    category: draft.category,
    enabled: draft.enabled
  };
}

function byteLength(text: string): number {
  return new TextEncoder().encode(text).length;
}

function isRuleSlug(id: string): boolean {
  return (
    id.length > 0 &&
    byteLength(id) <= CUSTOM_RULE_LIMITS.maxIdBytes &&
    /^[a-z0-9][a-z0-9_-]*$/.test(id)
  );
}

/**
 * Client-side checks that mirror the server. Returns the first problem or null.
 * The regex is only length-checked: the server owns the Rust regex syntax.
 */
export function validateCustomRule(
  rule: PrivacyCustomRule,
  otherIds: readonly string[]
): string | null {
  if (!isRuleSlug(rule.id)) {
    return "Id must use lowercase letters, digits, '-' or '_' (max 40) and start with a letter or digit.";
  }
  if (otherIds.includes(rule.id)) return 'Id is already used by another rule.';
  if (rule.keywords.length < 1 || rule.keywords.length > CUSTOM_RULE_LIMITS.maxKeywords) {
    return 'Add 1 to 20 keywords.';
  }
  for (const keyword of rule.keywords) {
    if (
      [...keyword].length < CUSTOM_RULE_LIMITS.minKeywordChars ||
      byteLength(keyword) > CUSTOM_RULE_LIMITS.maxKeywordBytes
    ) {
      return 'Each keyword needs 3 to 100 characters.';
    }
  }
  if (rule.regex.length === 0 || byteLength(rule.regex) > CUSTOM_RULE_LIMITS.maxRegexBytes) {
    return 'Regex needs 1 to 500 characters.';
  }
  if (!isPrivacyCategory(rule.category)) return 'Pick a category.';
  return null;
}

/** Check the whole list (count, unique ids, each rule). Returns the first problem with its rule id. */
export function validateCustomRuleList(
  rules: readonly PrivacyCustomRule[]
): { ruleId: string | null; message: string } | null {
  if (rules.length > CUSTOM_RULE_LIMITS.maxRules) {
    return { ruleId: null, message: 'At most 50 custom rules.' };
  }
  for (let i = 0; i < rules.length; i += 1) {
    const others = rules.filter((_, j) => j !== i).map((r) => r.id);
    const message = validateCustomRule(rules[i], others);
    if (message) return { ruleId: rules[i].id, message };
  }
  return null;
}

/** Rule id named by a server error such as "custom rule 'my-rule': reason", or null. */
export function ruleIdFromServerError(message: string): string | null {
  const match = /custom rule '([^']+)'/.exec(message);
  return match ? match[1] : null;
}

/** Short dialog message from a server rule error: drops the "invalid privacy policy: custom rule 'id':" prefix. */
export function ruleDialogError(message: string): string {
  const match = /custom rule '[^']*':\s*(.+)$/.exec(message);
  return match ? match[1] : message;
}

/** Rule dialog errors keyed by field. `form` holds errors that name no single input. */
export interface RuleFormErrors {
  form?: string;
  regex?: string;
}

/** Key a client or server rule message by field: regex problems go under the regex input. */
export function ruleFormErrors(message: string): RuleFormErrors {
  const text = ruleDialogError(message);
  return /^regex\b/i.test(text) ? { regex: text } : { form: text };
}

/**
 * Local checks before a draft is sent to the server: rule count (for new rules) and
 * client-side validation. Returns the rule to save or the first problem.
 */
export function prepareDraftRule(
  draft: CustomRuleDraft,
  rules: readonly PrivacyCustomRule[],
  editingId: string | null
): { rule: PrivacyCustomRule; error: null } | { rule: null; error: string } {
  const rule = draftToRule(draft);
  const others = rules.filter((r) => r.id !== editingId).map((r) => r.id);
  if (editingId === null && rules.length >= CUSTOM_RULE_LIMITS.maxRules) {
    return { rule: null, error: 'At most 50 custom rules.' };
  }
  const problem = validateCustomRule(rule, others);
  if (problem) return { rule: null, error: problem };
  return { rule, error: null };
}

/** Finding fields needed to draft a rule from it. */
export interface DraftableFinding {
  ruleId: string;
  start: number;
  end: number;
}

/** Heuristic and catalog findings can seed a custom rule. */
export function canDraftFromFinding(finding: { ruleId: string }): boolean {
  return finding.ruleId.startsWith('heuristic-') || finding.ruleId.startsWith('catalog-');
}

const MAX_PREFIX_CHARS = 24;
const FALLBACK_PREFIX_CHARS = 4;

export function escapeRegex(text: string): string {
  return text.replace(/[\\^$.|?*+()[\]{}]/g, '\\$&');
}

/** Literal start of a key: up to the last '-' or '_' near the start, else the first characters. */
function keyPrefix(value: string): string {
  let cut = -1;
  const limit = Math.min(value.length - 1, MAX_PREFIX_CHARS);
  for (let i = 0; i < limit; i += 1) {
    if (value[i] === '-' || value[i] === '_') cut = i + 1;
  }
  if (cut >= CUSTOM_RULE_LIMITS.minKeywordChars) return value.slice(0, cut);
  return value.slice(0, Math.min(FALLBACK_PREFIX_CHARS, value.length - 1));
}

/** Character class and length range that fit the characters after the prefix. */
function restShape(rest: string): string {
  const parts = [
    /[A-Z]/.test(rest) ? 'A-Z' : '',
    /[a-z]/.test(rest) ? 'a-z' : '',
    /[0-9]/.test(rest) ? '0-9' : '',
    rest.includes('-') ? '\\-' : '',
    rest.includes('_') ? '_' : ''
  ].join('');
  const known = /^[A-Za-z0-9_-]+$/.test(rest);
  const cls = known ? `[${parts}]` : '\\S';
  const min = Math.max(1, Math.floor(rest.length * 0.75));
  const max = Math.ceil(rest.length * 1.5);
  return `${cls}{${min},${max}}`;
}

export function idFromPrefix(prefix: string): string {
  const slug = prefix
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '')
    .slice(0, 30)
    .replace(/-+$/, '');
  return `${slug || 'my'}-key`;
}

/**
 * Draft a custom rule from one finding of a Test text scan. The keyword is the literal
 * prefix of the value and the regex is that prefix plus a shape of the rest. The value
 * itself is never copied into the draft. Returns null when the finding cannot give one.
 */
export function draftRuleFromFinding(
  text: string,
  finding: DraftableFinding
): CustomRuleDraft | null {
  const value = text.slice(finding.start, finding.end);
  if (value.length <= CUSTOM_RULE_LIMITS.minKeywordChars || /\s/.test(value)) return null;
  const prefix = keyPrefix(value);
  if (prefix.length < CUSTOM_RULE_LIMITS.minKeywordChars || prefix.length >= value.length) {
    return null;
  }
  return {
    id: idFromPrefix(prefix),
    keywordsText: prefix,
    regex: `${escapeRegex(prefix)}${restShape(value.slice(prefix.length))}`,
    category: 'secret',
    enabled: true
  };
}
