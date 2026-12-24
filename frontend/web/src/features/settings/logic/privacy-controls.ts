import type { PrivacyAllowlist } from './privacy-types.ts';

/** Limits mirror apps/server/src/features/privacy/rule_controls.rs. */
export const CONTROL_LIMITS = {
  maxRuleIds: 200,
  maxIdBytes: 80,
  maxLiterals: 200,
  maxRegexes: 100,
  maxEntryBytes: 500
} as const;

/** Rule id the server never lets a user disable. */
const RESERVED_RULE_ID = 'routrix-known-credential';
const CATALOG_PREFIX = 'catalog-';

export type ControlKind = 'disabled' | 'literal' | 'regex';
export type ControlField = 'disabledRules' | 'allowlist.literals' | 'allowlist.regex' | 'allowlist' | 'ruleActions';

/** The editable part of the policy: disabled rule ids and the allowlist. */
export interface PrivacyControls {
  disabledRules: string[];
  allowlist: PrivacyAllowlist;
}

export function cloneControls(controls: PrivacyControls): PrivacyControls {
  return {
    disabledRules: [...controls.disabledRules],
    allowlist: { literals: [...controls.allowlist.literals], regex: [...controls.allowlist.regex] }
  };
}

/** `catalog-<id>` shows as "Catalog · <id>". Other rule ids stay as they are. */
export function ruleSourceLabel(ruleId: string): string {
  if (ruleId.startsWith(CATALOG_PREFIX) && ruleId.length > CATALOG_PREFIX.length) {
    return `Catalog · ${ruleId.slice(CATALOG_PREFIX.length)}`;
  }
  return ruleId;
}

function byteLength(text: string): number {
  return new TextEncoder().encode(text).length;
}

/**
 * Best-effort regex compile check. The server uses Rust syntax, so leading inline flags
 * and `(?P<name>` groups are translated first. The server stays the authority.
 */
export function regexCompiles(pattern: string): boolean {
  const source = pattern.replace(/^\(\?[imsxU]+\)/, '').replace(/\(\?P</g, '(?<');
  try {
    new RegExp(source, 'u');
    return true;
  } catch {
    return false;
  }
}

function checkEntry(value: string, maxBytes: number, what: string): string | null {
  if (value.length === 0) return `Enter ${what}.`;
  if (byteLength(value) > maxBytes) return `Use at most ${maxBytes} bytes.`;
  return null;
}

/** Check one new entry against the limits. Returns the problem text or null. */
export function validateControlEntry(
  kind: ControlKind,
  value: string,
  controls: PrivacyControls
): string | null {
  if (kind === 'disabled') {
    const problem = checkEntry(value, CONTROL_LIMITS.maxIdBytes, 'a rule id');
    if (problem) return problem;
    if (value === RESERVED_RULE_ID) return 'Credential rules cannot be disabled.';
    if (controls.disabledRules.includes(value)) return 'This rule is already disabled.';
    if (controls.disabledRules.length >= CONTROL_LIMITS.maxRuleIds) return 'At most 200 disabled rules.';
    return null;
  }
  const list = kind === 'literal' ? controls.allowlist.literals : controls.allowlist.regex;
  const max = kind === 'literal' ? CONTROL_LIMITS.maxLiterals : CONTROL_LIMITS.maxRegexes;
  const problem = checkEntry(value, CONTROL_LIMITS.maxEntryBytes, kind === 'literal' ? 'a value' : 'a regex');
  if (problem) return problem;
  if (list.includes(value)) return 'This entry is already in the list.';
  if (list.length >= max) return `At most ${max} entries.`;
  if (kind === 'regex' && !regexCompiles(value)) return 'This regex does not compile.';
  return null;
}

/** Add one entry. Returns the new controls, or the problem text when the entry is rejected. */
export function addControlEntry(
  controls: PrivacyControls,
  kind: ControlKind,
  raw: string
): { controls: PrivacyControls; error: null } | { controls: null; error: string } {
  // Rule ids are trimmed. Allowlist values are kept exact, because they are matched as typed.
  const value = kind === 'disabled' ? raw.trim() : raw;
  const error = validateControlEntry(kind, value, controls);
  if (error) return { controls: null, error };
  const next = cloneControls(controls);
  if (kind === 'disabled') next.disabledRules.push(value);
  else if (kind === 'literal') next.allowlist.literals.push(value);
  else next.allowlist.regex.push(value);
  return { controls: next, error: null };
}

export function removeControlEntry(
  controls: PrivacyControls,
  kind: ControlKind,
  value: string
): PrivacyControls {
  const next = cloneControls(controls);
  if (kind === 'disabled') next.disabledRules = next.disabledRules.filter((v) => v !== value);
  if (kind === 'literal') next.allowlist.literals = next.allowlist.literals.filter((v) => v !== value);
  if (kind === 'regex') next.allowlist.regex = next.allowlist.regex.filter((v) => v !== value);
  return next;
}

/**
 * Field and reason from a server error such as
 * "invalid privacy policy: field 'allowlist.regex': invalid regex", or null.
 */
export function controlErrorFromServer(
  message: string
): { field: ControlField; reason: string } | null {
  const match = /field '(disabledRules|ruleActions|allowlist(?:\.literals|\.regex)?)':\s*(.+)$/.exec(message);
  return match ? { field: match[1] as ControlField, reason: match[2] } : null;
}
