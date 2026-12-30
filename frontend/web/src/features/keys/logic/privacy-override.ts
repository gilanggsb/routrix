import type { ApiKeyPrivacyPolicy } from '../../../lib/api-client.ts';
import {
  addControlEntry,
  effectivePrivacyPreset,
  privacyPresetLabel,
  removeControlEntry,
  PRIVACY_CATEGORY_META,
  type PrivacyAction,
  type PrivacyCategory,
  type PrivacyFirewallConfig,
  type PrivacyGuardFailure,
  type PrivacyMode
} from '../../settings/logic/privacy-pure.ts';
import {
  isGuardFailure,
  isPrivacyAction,
  isPrivacyMode
} from '../../settings/logic/privacy-config.ts';

export type PrivacyChoice = 'global' | 'override';

/** Categories a key may change. `credential` is always sent as block. */
export type OverrideCategory = Exclude<PrivacyCategory, 'credential'>;

export const OVERRIDE_CATEGORIES = PRIVACY_CATEGORY_META.filter(
  (meta) => meta.id !== 'credential'
) as ReadonlyArray<{ id: OverrideCategory; label: string }>;

export const OVERRIDE_MODES: readonly PrivacyMode[] = ['off', 'log_only', 'redact'];
export const OVERRIDE_ACTIONS: readonly PrivacyAction[] = ['log_only', 'redact', 'block'];

export const GUARD_FAILURE_OPTIONS: ReadonlyArray<{ value: PrivacyGuardFailure; label: string }> = [
  { value: 'fail_closed', label: 'Fail closed (reject the request)' },
  { value: 'fail_open', label: 'Fail open (send the original text)' }
];

/** Editable copy of a key's privacy override. */
export interface PrivacyOverrideDraft {
  mode: PrivacyMode;
  onGuardFailure: PrivacyGuardFailure;
  categories: Record<OverrideCategory, PrivacyAction>;
  disabledRules: string[];
  ruleActions: Record<string, PrivacyAction>;
}

export interface PrivacyKeyState {
  choice: PrivacyChoice;
  draft: PrivacyOverrideDraft;
}

function pickAction(
  override: ApiKeyPrivacyPolicy | null | undefined,
  global: PrivacyFirewallConfig,
  category: OverrideCategory
): PrivacyAction {
  const candidate = override?.categories?.[category];
  return isPrivacyAction(candidate) ? candidate : global.categories[category];
}

function pickRuleActions(
  raw: Record<string, string> | undefined,
  fallback: Record<string, PrivacyAction>
): Record<string, PrivacyAction> {
  if (!raw) return { ...fallback };
  const out: Record<string, PrivacyAction> = {};
  for (const [id, action] of Object.entries(raw)) {
    if (isPrivacyAction(action)) out[id] = action;
  }
  return out;
}

/** Draft from a key override. Fields the key does not override start from the global policy. */
export function overrideDraftFrom(
  override: ApiKeyPrivacyPolicy | null | undefined,
  global: PrivacyFirewallConfig
): PrivacyOverrideDraft {
  const categories = {} as Record<OverrideCategory, PrivacyAction>;
  for (const meta of OVERRIDE_CATEGORIES) categories[meta.id] = pickAction(override, global, meta.id);
  return {
    mode: isPrivacyMode(override?.mode) ? override.mode : global.mode,
    onGuardFailure: isGuardFailure(override?.onGuardFailure)
      ? override.onGuardFailure
      : global.onGuardFailure,
    categories,
    disabledRules: Array.isArray(override?.disabledRules)
      ? override.disabledRules.filter((id) => typeof id === 'string')
      : [...global.disabledRules],
    ruleActions: pickRuleActions(override?.ruleActions, global.ruleActions)
  };
}

export function privacyStateFromKey(
  override: ApiKeyPrivacyPolicy | null | undefined,
  global: PrivacyFirewallConfig
): PrivacyKeyState {
  return { choice: override ? 'override' : 'global', draft: overrideDraftFrom(override, global) };
}

/**
 * Value for `privacyPolicy` in the key PUT body: `null` clears the override, an object sets it,
 * `undefined` (key stays on global) leaves the field out.
 */
export function buildPrivacyPolicyPayload(
  choice: PrivacyChoice,
  draft: PrivacyOverrideDraft,
  current: ApiKeyPrivacyPolicy | null | undefined
): ApiKeyPrivacyPolicy | null | undefined {
  if (choice === 'global') return current ? null : undefined;
  const categories: Record<string, string> = { credential: 'block' };
  for (const meta of OVERRIDE_CATEGORIES) categories[meta.id] = draft.categories[meta.id];
  const policy: ApiKeyPrivacyPolicy = {
    mode: draft.mode,
    categories,
    disabledRules: [...draft.disabledRules],
    onGuardFailure: draft.onGuardFailure
  };
  // The modal has no ruleActions editor: keep only what the key already overrides,
  // so a key without its own ruleActions keeps following the global ones.
  if (current?.ruleActions) policy.ruleActions = { ...draft.ruleActions };
  return policy;
}

/** One-line summary of the global policy for the "Use global policy" card. */
export function globalPolicySummary(global: PrivacyFirewallConfig): string {
  if (global.mode === 'off') return 'Off';
  const blocked = OVERRIDE_CATEGORIES.filter((m) => global.categories[m.id] === 'block').map(
    (m) => m.label.toLowerCase()
  );
  const label = privacyPresetLabel(effectivePrivacyPreset(global.mode, global.categories));
  return blocked.length > 0 ? `${label}, blocks ${blocked.join(', ')}` : label;
}

/** Add a disabled rule id to the draft. Returns the new draft or the problem text. */
export function addDisabledRule(
  draft: PrivacyOverrideDraft,
  raw: string
): { draft: PrivacyOverrideDraft; error: null } | { draft: null; error: string } {
  const result = addControlEntry(
    { disabledRules: draft.disabledRules, allowlist: { literals: [], regex: [] } },
    'disabled',
    raw
  );
  if (result.error !== null) return { draft: null, error: result.error };
  return { draft: { ...draft, disabledRules: result.controls.disabledRules }, error: null };
}

export function removeDisabledRule(draft: PrivacyOverrideDraft, id: string): PrivacyOverrideDraft {
  const next = removeControlEntry(
    { disabledRules: draft.disabledRules, allowlist: { literals: [], regex: [] } },
    'disabled',
    id
  );
  return { ...draft, disabledRules: next.disabledRules };
}

