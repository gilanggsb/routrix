import type { PrivacyFirewallConfig } from '../../settings/logic/privacy-types.ts';
import { CONTROL_LIMITS, validateControlEntry } from '../../settings/logic/privacy-controls.ts';

/** Rule id the server never lets a user disable or relax. */
const RESERVED_RULE_ID = 'routrix-known-credential';

export type RuleShortcutKind = 'log_only' | 'disable';

/** Credential rules (and the known-credential rule) have no shortcut. */
export function canShortcutRule(ruleId: string, category: string | undefined): boolean {
  return ruleId !== RESERVED_RULE_ID && category !== 'credential';
}

export interface RuleShortcutState {
  logOnly: boolean;
  disabled: boolean;
}

/** What the saved policy already does with this rule. */
export function ruleShortcutState(
  config: Pick<PrivacyFirewallConfig, 'disabledRules' | 'ruleActions'>,
  ruleId: string
): RuleShortcutState {
  return {
    logOnly: config.ruleActions[ruleId] === 'log_only',
    disabled: config.disabledRules.includes(ruleId)
  };
}

export type RuleShortcutResult =
  | { config: PrivacyFirewallConfig; error: null }
  | { config: null; error: string };

/** Copy of the saved config with one `ruleActions` or `disabledRules` entry added. */
export function applyRuleShortcut(
  config: PrivacyFirewallConfig,
  ruleId: string,
  kind: RuleShortcutKind
): RuleShortcutResult {
  const state = ruleShortcutState(config, ruleId);
  if (kind === 'disable') {
    const problem = validateControlEntry('disabled', ruleId, {
      disabledRules: config.disabledRules,
      allowlist: config.allowlist
    });
    if (problem) return { config: null, error: problem };
    return { config: { ...config, disabledRules: [...config.disabledRules, ruleId] }, error: null };
  }
  if (state.logOnly) return { config: null, error: 'This rule is already set to log only.' };
  const known = Object.keys(config.ruleActions).length;
  if (known >= CONTROL_LIMITS.maxRuleIds && !(ruleId in config.ruleActions)) {
    return { config: null, error: `At most ${CONTROL_LIMITS.maxRuleIds} rule actions.` };
  }
  if (new TextEncoder().encode(ruleId).length > CONTROL_LIMITS.maxIdBytes) {
    return { config: null, error: `Use at most ${CONTROL_LIMITS.maxIdBytes} bytes.` };
  }
  return { config: { ...config, ruleActions: { ...config.ruleActions, [ruleId]: 'log_only' } }, error: null };
}

export interface RuleShortcutCopy {
  title: string;
  body: string;
  confirmLabel: string;
}

export function ruleShortcutCopy(ruleId: string, kind: RuleShortcutKind, unsavedCount = 0): RuleShortcutCopy {
  const note =
    unsavedCount > 0
      ? ` You have ${unsavedCount} unsaved ${unsavedCount === 1 ? 'change' : 'changes'} on the Policy and Custom rules tabs. They are discarded when this saves.`
      : '';
  if (kind === 'log_only') {
    return {
      title: 'Set rule to log only?',
      body: `Matches of ${ruleId} will be counted but not changed or blocked. This saves now.${note}`,
      confirmLabel: 'Set to log only'
    };
  }
  return {
    title: 'Disable rule?',
    body: `${ruleId} will stop detecting matches. You can enable it again on the Policy tab. This saves now.${note}`,
    confirmLabel: 'Disable rule'
  };
}
