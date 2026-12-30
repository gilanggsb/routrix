import {
  PRIVACY_CATEGORY_META,
  type PrivacyAction,
  type PrivacyCategories,
  type PrivacyCategoryMeta
} from '../../settings/logic/privacy-types.ts';

export const CREDENTIALS_LABEL = 'Routrix credentials';

/** Summary order: the strictest action first. */
export const ACTION_ORDER: readonly PrivacyAction[] = ['block', 'redact', 'log_only'];

export const ACTION_LABELS: Record<PrivacyAction, string> = {
  block: 'Block',
  redact: 'Redact',
  log_only: 'Log only'
};

/** The types the Policy tab shows. Names have no built-in detector, so their saved action has no row. */
export const VISIBLE_CATEGORY_META: readonly PrivacyCategoryMeta[] = PRIVACY_CATEGORY_META.filter(
  (meta) => meta.id !== 'person'
);

export const DETECTION_NOTE =
  'Addresses are found by Indonesian patterns (Jl., RT/RW, Kel./Kec., postal code). ' +
  'Names are found only by custom rules: add one on the Rules tab with the Person name category.';

/** Type names per action for the summary. Routrix credentials are always in Block. */
export function groupByAction(categories: PrivacyCategories): Record<PrivacyAction, string[]> {
  const groups: Record<PrivacyAction, string[]> = { block: [CREDENTIALS_LABEL], redact: [], log_only: [] };
  for (const meta of VISIBLE_CATEGORY_META) {
    groups[categories[meta.id]].push(meta.label);
  }
  return groups;
}

/** Rule ids that have their own action or are switched off. Blank ids are ignored. */
export function ownActionRuleIds(ruleActionIds: readonly string[], disabledRules: readonly string[]): string[] {
  return [...new Set([...ruleActionIds, ...disabledRules].map((id) => id.trim()).filter(Boolean))];
}

/** How many rules with their own action each type has. Ids with no known type are not counted. */
export function ruleDiffByCategory(
  ids: readonly string[],
  categoryOf: (id: string) => string | undefined
): Record<string, number> {
  const counts: Record<string, number> = {};
  for (const id of ids) {
    const category = categoryOf(id);
    if (category) counts[category] = (counts[category] ?? 0) + 1;
  }
  return counts;
}
