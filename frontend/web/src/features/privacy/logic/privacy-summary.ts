import {
  PRIVACY_CATEGORY_META,
  type PrivacyAction,
  type PrivacyCategories,
  type PrivacyCategory,
  type PrivacyNerConfig,
  type PrivacyNerThresholds
} from '../../settings/logic/privacy-types.ts';
import { defaultPrivacyNer } from '../../settings/logic/privacy-ner-config.ts';
import { NER_THRESHOLD_MAX, NER_THRESHOLD_MIN } from './ner-thresholds.ts';

export const CREDENTIALS_LABEL = 'Routrix credentials';

/** Summary order: the strictest action first. */
export const ACTION_ORDER: readonly PrivacyAction[] = ['block', 'redact', 'log_only'];

export const ACTION_LABELS: Record<PrivacyAction, string> = {
  block: 'Block',
  redact: 'Redact',
  log_only: 'Log only'
};

/** Types that only the local model can find. */
export const NER_CATEGORIES: readonly PrivacyCategory[] = ['person', 'address'];

export function isNerCategory(category: PrivacyCategory): boolean {
  return NER_CATEGORIES.includes(category);
}

/**
 * Type names per action for the summary. Name and address types are left out unless the
 * model is on. Routrix credentials are always in Block.
 */
export function groupByAction(
  categories: PrivacyCategories,
  nerOn: boolean
): Record<PrivacyAction, string[]> {
  const groups: Record<PrivacyAction, string[]> = { block: [CREDENTIALS_LABEL], redact: [], log_only: [] };
  for (const meta of PRIVACY_CATEGORY_META) {
    if (isNerCategory(meta.id) && !nerOn) continue;
    groups[categories[meta.id]].push(meta.label);
  }
  return groups;
}

export type SensitivityPreset = 'fewer' | 'balanced' | 'more';
export type SensitivityState = SensitivityPreset | 'custom';

export const SENSITIVITY_LABELS: Record<SensitivityState, string> = {
  fewer: 'Fewer false alarms',
  balanced: 'Balanced',
  more: 'Catch more',
  custom: 'Custom'
};

export const SENSITIVITY_PRESETS: readonly SensitivityPreset[] = ['fewer', 'balanced', 'more'];

/** Distance of the Fewer and Catch more presets from Balanced. */
const PRESET_STEP = 0.15;

function round3(value: number): number {
  return Math.round(value * 1000) / 1000;
}

function clampThreshold(value: number): number {
  return round3(Math.min(NER_THRESHOLD_MAX, Math.max(NER_THRESHOLD_MIN, value)));
}

/** Thresholds of a preset. Balanced is the default. The others move by 0.15, kept in the valid range. */
export function presetThresholds(preset: SensitivityPreset): PrivacyNerThresholds {
  const base = defaultPrivacyNer().thresholds;
  const shift = preset === 'fewer' ? PRESET_STEP : preset === 'more' ? -PRESET_STEP : 0;
  return { person: clampThreshold(base.person + shift), address: clampThreshold(base.address + shift) };
}

/** The preset that matches the thresholds exactly, or `custom`. */
export function sensitivityPreset(thresholds: PrivacyNerThresholds): SensitivityState {
  const match = SENSITIVITY_PRESETS.find((preset) => {
    const wanted = presetThresholds(preset);
    return (
      Math.round(thresholds.person * 1000) === Math.round(wanted.person * 1000) &&
      Math.round(thresholds.address * 1000) === Math.round(wanted.address * 1000)
    );
  });
  return match ?? 'custom';
}

/** Memory choices: parallel scans 2 is the default, 1 uses less RAM. */
export const MEMORY_CHOICES: ReadonlyArray<{ value: number; label: string }> = [
  { value: 2, label: 'Faster (default)' },
  { value: 1, label: 'Lower memory' }
];

/** True when two NER settings are equal. */
export function sameNerConfig(a: PrivacyNerConfig, b: PrivacyNerConfig): boolean {
  return (
    a.enabled === b.enabled &&
    a.thresholds.person === b.thresholds.person &&
    a.thresholds.address === b.thresholds.address &&
    a.idleUnloadMinutes === b.idleUnloadMinutes &&
    a.concurrency === b.concurrency
  );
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
