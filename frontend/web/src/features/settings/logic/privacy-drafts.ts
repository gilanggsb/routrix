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
