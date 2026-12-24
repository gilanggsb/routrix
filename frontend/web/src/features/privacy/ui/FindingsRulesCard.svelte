<script lang="ts">
  import FindingsBars from './FindingsBars.svelte';
  import RuleShortcutDialog from './RuleShortcutDialog.svelte';
  import {
    canShortcutRule,
    ruleShortcutCopy,
    ruleShortcutState,
    type RuleShortcutKind
  } from '../logic/rule-shortcut';
  import type { BarRow } from '../logic/findings';
  import type { PrivacyFirewallConfig } from '../../settings/logic/privacy-types';

  interface Props {
    rows: BarRow[];
    /** Saved policy. The shortcuts read it to show what a rule already does. */
    policy: PrivacyFirewallConfig;
    busy: boolean;
    /** Unsaved edits on other tabs. A shortcut save discards them. */
    unsavedCount: number;
    /** Save one rule shortcut through the normal save flow. */
    onruleshortcut: (ruleId: string, kind: RuleShortcutKind) => Promise<boolean>;
  }

  let { rows, policy, busy, unsavedCount, onruleshortcut }: Props = $props();

  let pending = $state<{ ruleId: string; kind: RuleShortcutKind } | null>(null);
  let pendingCopy = $derived(pending ? ruleShortcutCopy(pending.ruleId, pending.kind, unsavedCount) : null);

  function shortcutOf(row: BarRow) {
    return canShortcutRule(row.key, row.category) ? ruleShortcutState(policy, row.key) : null;
  }

  async function confirmShortcut(): Promise<void> {
    if (!pending || busy) return;
    const { ruleId, kind } = pending;
    await onruleshortcut(ruleId, kind);
    // Success shows the notice and failure shows the error banner, both at page level.
    pending = null;
  }
</script>

<FindingsBars
  {rows}
  label="Findings per rule"
  stacked
  mono
  shortcutState={shortcutOf}
  menuDisabled={busy}
  onshortcut={(ruleId, kind) => (pending = { ruleId, kind })}
/>

<RuleShortcutDialog
  copy={pendingCopy}
  {busy}
  onclose={() => {
    if (!busy) pending = null;
  }}
  onconfirm={() => void confirmShortcut()}
/>
