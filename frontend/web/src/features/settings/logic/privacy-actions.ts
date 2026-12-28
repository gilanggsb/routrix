import type { PrivacyAction, PrivacyFirewallConfig } from './privacy-types.ts';
import { CONTROL_LIMITS } from './privacy-controls.ts';
import { PRIVACY_CATEGORIES } from './privacy-types.ts';
import { clonePrivacyNer } from './privacy-ner-config.ts';

/** One editable row of the per-rule actions list. The id may still be blank in a draft. */
export interface RuleActionRow {
  id: string;
  action: PrivacyAction;
}

export function ruleActionRows(actions: Record<string, PrivacyAction>): RuleActionRow[] {
  return Object.entries(actions).map(([id, action]) => ({ id, action }));
}

/** Map for the save payload. Ids are trimmed and blank rows are dropped. */
export function rowsToRuleActions(rows: readonly RuleActionRow[]): Record<string, PrivacyAction> {
  const out: Record<string, PrivacyAction> = {};
  for (const row of rows) {
    const id = row.id.trim();
    if (id) out[id] = row.action;
  }
  return out;
}

export function addRuleActionRow(rows: readonly RuleActionRow[]): RuleActionRow[] {
  return [...rows, { id: '', action: 'redact' }];
}

export function updateRuleActionRow(
  rows: readonly RuleActionRow[],
  index: number,
  patch: Partial<RuleActionRow>
): RuleActionRow[] {
  return rows.map((row, i) => (i === index ? { ...row, ...patch } : { ...row }));
}

export function removeRuleActionRow(rows: readonly RuleActionRow[], index: number): RuleActionRow[] {
  return rows.filter((_, i) => i !== index).map((row) => ({ ...row }));
}

export interface RuleActionProblem {
  index: number;
  message: string;
}

/** First problem in the list, or null. Mirrors the server limits; the server stays the authority. */
export function validateRuleActionRows(rows: readonly RuleActionRow[]): RuleActionProblem | null {
  const seen = new Set<string>();
  for (let index = 0; index < rows.length; index += 1) {
    const id = rows[index].id.trim();
    if (!id) return { index, message: 'Enter a rule id.' };
    if (new TextEncoder().encode(id).length > CONTROL_LIMITS.maxIdBytes) {
      return { index, message: `Use at most ${CONTROL_LIMITS.maxIdBytes} bytes.` };
    }
    if (seen.has(id)) return { index, message: 'This rule id is already listed.' };
    seen.add(id);
  }
  if (rows.length > CONTROL_LIMITS.maxRuleIds) {
    return { index: rows.length - 1, message: `At most ${CONTROL_LIMITS.maxRuleIds} rule actions.` };
  }
  return null;
}

function differing<T>(a: readonly T[], b: readonly T[]): number {
  const left = new Set(a);
  const right = new Set(b);
  let count = 0;
  for (const item of left) if (!right.has(item)) count += 1;
  for (const item of right) if (!left.has(item)) count += 1;
  return count;
}

function changedKeys<T>(a: Record<string, T>, b: Record<string, T>, same: (x: T, y: T) => boolean): number {
  let count = 0;
  for (const key of new Set([...Object.keys(a), ...Object.keys(b)])) {
    if (!(key in a) || !(key in b) || !same(a[key], b[key])) count += 1;
  }
  return count;
}

function ruleMap(config: PrivacyFirewallConfig): Record<string, string> {
  const out: Record<string, string> = {};
  for (const rule of config.customRules) out[rule.id] = JSON.stringify(rule);
  return out;
}

/** One per NER setting that differs: on or off, sensitivity, memory, idle unload. */
function nerChanges(saved: PrivacyFirewallConfig, draft: PrivacyFirewallConfig): number {
  const a = clonePrivacyNer(saved.ner);
  const b = clonePrivacyNer(draft.ner);
  const diffs = [
    a.enabled !== b.enabled,
    a.thresholds.person !== b.thresholds.person || a.thresholds.address !== b.thresholds.address,
    a.concurrency !== b.concurrency,
    a.idleUnloadMinutes !== b.idleUnloadMinutes
  ];
  return diffs.filter(Boolean).length;
}

/** Number of edits between the saved policy and the draft. One per category, entry, rule or setting. */
export function countUnsavedChanges(saved: PrivacyFirewallConfig, draft: PrivacyFirewallConfig): number {
  let count = saved.mode === draft.mode ? 0 : 1;
  for (const key of PRIVACY_CATEGORIES) {
    if (saved.categories[key] !== draft.categories[key]) count += 1;
  }
  count += differing(saved.disabledRules, draft.disabledRules);
  count += differing(saved.allowlist.literals, draft.allowlist.literals);
  count += differing(saved.allowlist.regex, draft.allowlist.regex);
  count += changedKeys(ruleMap(saved), ruleMap(draft), (x, y) => x === y);
  count += changedKeys(saved.ruleActions, draft.ruleActions, (x, y) => x === y);
  if (saved.onGuardFailure !== draft.onGuardFailure) count += 1;
  return count + nerChanges(saved, draft);
}

export function unsavedChangesText(count: number): string {
  if (count === 0) return 'No unsaved changes.';
  return count === 1 ? '1 unsaved change.' : `${count} unsaved changes.`;
}

export interface SaveErrorView {
  title: string;
  detail: string;
}

/**
 * Readable form of a failed privacy save. The text comes from the API client, for example
 * "Request rejected (400): invalid privacy policy: field 'ruleActions': unknown action".
 */
export function formatPrivacySaveError(message: string): SaveErrorView {
  const body = message.replace(/^Request rejected \(\d+\):\s*/, '');
  const rule = /^(.*?):\s*custom rule '([^']*)':\s*(.+)$/.exec(body);
  if (rule) return { title: 'Could not save privacy settings', detail: `Custom rule "${rule[2]}": ${rule[3]}` };
  const field = /^(.*?):\s*field '([^']*)':\s*(.+)$/.exec(body);
  if (field) return { title: 'Could not save privacy settings', detail: `Field "${field[2]}": ${field[3]}` };
  return { title: 'Could not save privacy settings', detail: body };
}
