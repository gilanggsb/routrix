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
