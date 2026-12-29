import {
  PRIVACY_CATEGORY_META,
  type PrivacyFirewallConfig,
  type PrivacyMode
} from '../../settings/logic/privacy-types.ts';
import { clonePrivacyNer } from '../../settings/logic/privacy-ner-config.ts';
import { effectivePrivacyPreset, privacyPresetLabel } from '../../settings/logic/privacy-preset.ts';
import { privacyModeLabel } from '../../settings/logic/privacy-mode.ts';
import { ACTION_LABELS, MEMORY_CHOICES, SENSITIVITY_LABELS, sensitivityPreset } from './privacy-summary.ts';

const GUARD_LABELS: Record<string, string> = {
  fail_closed: 'Stop the request',
  fail_open: 'Send it anyway'
};

function plural(count: number, one: string, many: string): string {
  return `${count} ${count === 1 ? one : many}`;
}

/** Items in `next` that are not in `previous`. */
function added(previous: readonly string[], next: readonly string[]): number {
  const before = new Set(previous);
  return next.filter((item) => !before.has(item)).length;
}

function addedRemoved(label: string, previous: readonly string[], next: readonly string[]): string | null {
  const parts = [
    ...(added(previous, next) ? [`${added(previous, next)} added`] : []),
    ...(added(next, previous) ? [`${added(next, previous)} removed`] : [])
  ];
  return parts.length ? `${label}: ${parts.join(', ')}` : null;
}

/** Count of keys whose value was added, removed or changed. */
function changedKeyCount(a: Record<string, string>, b: Record<string, string>): number {
  return [...new Set([...Object.keys(a), ...Object.keys(b)])].filter((key) => a[key] !== b[key]).length;
}

function customRulesLine(saved: PrivacyFirewallConfig, draft: PrivacyFirewallConfig): string | null {
  const byId = (config: PrivacyFirewallConfig) =>
    Object.fromEntries(config.customRules.map((rule) => [rule.id, JSON.stringify(rule)]));
  const a = byId(saved);
  const b = byId(draft);
  const ids = [...new Set([...Object.keys(a), ...Object.keys(b)])];
  const parts = [
    [ids.filter((id) => !(id in a)).length, 'added'],
    [ids.filter((id) => id in a && id in b && a[id] !== b[id]).length, 'changed'],
    [ids.filter((id) => !(id in b)).length, 'removed']
  ]
    .filter(([count]) => (count as number) > 0)
    .map(([count, word]) => `${count} ${word}`);
  return parts.length ? `Custom rules: ${parts.join(', ')}` : null;
}

/**
 * Short lines for the Save bar: one per changed mode, type, setting or group of rules.
 * `modeChoice` is the mode picked on the Mode card, which is saved only after a confirm.
 */
export function buildChangeList(
  saved: PrivacyFirewallConfig,
  draft: PrivacyFirewallConfig,
  modeChoice: PrivacyMode | null = null
): string[] {
  const lines: string[] = [];
  if (modeChoice) {
    const from = privacyPresetLabel(effectivePrivacyPreset(saved.mode, saved.categories));
    lines.push(`Mode: ${from} -> ${privacyModeLabel(modeChoice)}`);
  }
  for (const meta of PRIVACY_CATEGORY_META) {
    const from = saved.categories[meta.id];
    const to = draft.categories[meta.id];
    if (from !== to) lines.push(`${meta.label}: ${ACTION_LABELS[from]} -> ${ACTION_LABELS[to]}`);
  }

  const a = clonePrivacyNer(saved.ner);
  const b = clonePrivacyNer(draft.ner);
  if (a.enabled !== b.enabled) lines.push(`Names and addresses: ${b.enabled ? 'on' : 'off'}`);
  const sensFrom = sensitivityPreset(a.thresholds);
  const sensTo = sensitivityPreset(b.thresholds);
  if (a.thresholds.person !== b.thresholds.person || a.thresholds.address !== b.thresholds.address) {
    lines.push(`Sensitivity: ${SENSITIVITY_LABELS[sensFrom]} -> ${SENSITIVITY_LABELS[sensTo]}`);
  }
  if (a.concurrency !== b.concurrency) {
    const label = (value: number) =>
      (MEMORY_CHOICES.find((choice) => choice.value === value)?.label ?? String(value)).replace(/ \(default\)$/, '');
    lines.push(`Memory: ${label(a.concurrency)} -> ${label(b.concurrency)}`);
  }
  if (saved.onGuardFailure !== draft.onGuardFailure) {
    lines.push(
      `If checking fails: ${GUARD_LABELS[saved.onGuardFailure]} -> ${GUARD_LABELS[draft.onGuardFailure]}`
    );
  }

  const ruleCount =
    changedKeyCount(saved.ruleActions, draft.ruleActions) +
    added(saved.disabledRules, draft.disabledRules) +
    added(draft.disabledRules, saved.disabledRules);
  if (ruleCount) lines.push(plural(ruleCount, 'rule action', 'rule actions'));

  const custom = customRulesLine(saved, draft);
  if (custom) lines.push(custom);
  const entries = (config: PrivacyFirewallConfig) => [
    ...config.allowlist.literals.map((item) => `literal:${item}`),
    ...config.allowlist.regex.map((item) => `regex:${item}`)
  ];
  const allow = addedRemoved('Always allow', entries(saved), entries(draft));
  if (allow) lines.push(allow);
  return lines;
}
