import type { PrivacyControls } from './privacy-controls.ts';
import { cloneControls } from './privacy-controls.ts';
import { clonePrivacyCategories, cloneCustomRules } from './privacy-config.ts';
import { clonePrivacyNer } from './privacy-ner-config.ts';
import { ruleActionRows, rowsToRuleActions, type RuleActionRow } from './privacy-actions.ts';
import { buildPrivacyFirewallPatch } from './privacy-config.ts';
import type {
  PrivacyCategories,
  PrivacyCustomRule,
  PrivacyFirewallConfig,
  PrivacyGuardFailure,
  PrivacyMode,
  PrivacyNerConfig
} from './privacy-types.ts';

/** Everything the Policy and Custom rules tabs edit before a save. */
export interface PrivacyDrafts {
  categories: PrivacyCategories;
  rules: PrivacyCustomRule[];
  controls: PrivacyControls;
  actionRows: RuleActionRow[];
  guard: PrivacyGuardFailure;
  ner?: PrivacyNerConfig;
}

/** Fresh drafts copied from the saved policy, so edits never touch saved state. */
export function draftsFromSaved(saved: PrivacyFirewallConfig): PrivacyDrafts {
  return {
    categories: clonePrivacyCategories(saved.categories),
    rules: cloneCustomRules(saved.customRules),
    controls: cloneControls(saved),
    actionRows: ruleActionRows(saved.ruleActions),
    guard: saved.onGuardFailure,
    ner: clonePrivacyNer(saved.ner)
  };
}

function sameValue(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (typeof a !== 'object' || typeof b !== 'object' || a === null || b === null) return false;
  if (Array.isArray(a) !== Array.isArray(b)) return false;
  const left = a as Record<string, unknown>;
  const right = b as Record<string, unknown>;
  const keys = Object.keys(left);
  if (keys.length !== Object.keys(right).length) return false;
  return keys.every((key) => key in right && sameValue(left[key], right[key]));
}

export type MergedDrafts = Omit<PrivacyDrafts, 'ner'>;

/**
 * Drafts after the saved policy reloads. A group the user did not edit (it still equals
 * the drafts of the old baseline) follows the new saved policy. An edited group is kept.
 */
export function mergeDraftsOnReload(
  baseline: PrivacyFirewallConfig,
  nextSaved: PrivacyFirewallConfig,
  draft: MergedDrafts
): MergedDrafts {
  const old = draftsFromSaved(baseline);
  const next = draftsFromSaved(nextSaved);
  return {
    categories: sameValue(draft.categories, old.categories) ? next.categories : draft.categories,
    rules: sameValue(draft.rules, old.rules) ? next.rules : draft.rules,
    controls: sameValue(draft.controls, old.controls) ? next.controls : draft.controls,
    actionRows: sameValue(draft.actionRows, old.actionRows) ? next.actionRows : draft.actionRows,
    guard: draft.guard === old.guard ? next.guard : draft.guard
  };
}

/** Save payload: every draft, including rule actions and the guard failure setting. */
export function buildDraftPayload(
  mode: PrivacyMode,
  categories: PrivacyCategories,
  drafts: Omit<PrivacyDrafts, 'categories'>
): PrivacyFirewallConfig {
  return buildPrivacyFirewallPatch({
    mode,
    categories,
    customRules: drafts.rules,
    ...cloneControls(drafts.controls),
    ruleActions: rowsToRuleActions(drafts.actionRows),
    onGuardFailure: drafts.guard,
    ner: clonePrivacyNer(drafts.ner)
  }).privacyFirewall;
}

/** Banner text for the saved mode. Null when the firewall is off. */
export function modeBannerText(mode: PrivacyMode): string | null {
  if (mode === 'off') return null;
  const base = 'Prompts are scanned and findings are recorded without values. Each category follows its own action.';
  if (mode === 'redact') {
    return `${base} Redact swaps values for placeholders like <RTX_EMAIL_1> and restores them in the response. Block rejects requests, and Log only leaves them unchanged.`;
  }
  if (mode === 'block') {
    return `${base} Block rejects requests that contain sensitive data. Redact swaps values for placeholders like <RTX_EMAIL_1>, and Log only leaves them unchanged.`;
  }
  return `${base} Redact swaps values for placeholders like <RTX_EMAIL_1>, Block rejects requests, and Log only leaves them unchanged.`;
}

export interface ModePreset {
  mode: PrivacyMode;
  label: string;
  hint: string;
}

export const MODE_PRESETS: readonly ModePreset[] = [
  { mode: 'off', label: 'Off', hint: 'No scanning. Nothing recorded.' },
  { mode: 'log_only', label: 'Log only', hint: 'Record findings. Traffic unchanged.' },
  { mode: 'redact', label: 'Redact', hint: 'Replace matches with placeholders.' },
  { mode: 'block', label: 'Block', hint: 'Reject requests with sensitive data.' }
];
