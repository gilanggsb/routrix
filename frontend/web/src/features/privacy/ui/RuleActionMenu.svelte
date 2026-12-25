<script lang="ts">
  import type { RuleShortcutKind, RuleShortcutState } from '../logic/rule-shortcut';

  interface Props {
    ruleId: string;
    status: RuleShortcutState;
    disabled?: boolean;
    onpick: (ruleId: string, kind: RuleShortcutKind) => void;
  }

  let { ruleId, status, disabled = false, onpick }: Props = $props();
  let open = $state(false);

  function pick(kind: RuleShortcutKind): void {
    open = false;
    onpick(ruleId, kind);
  }
</script>

<span class="menu">
  <button
    type="button"
    class="trigger"
    aria-haspopup="true"
    aria-expanded={open}
    aria-label={`Actions for rule ${ruleId}`}
    {disabled}
    onclick={() => (open = !open)}
  >
    Actions
  </button>
  {#if open}
    <span class="items" role="group" aria-label={`Choices for rule ${ruleId}`}>
      <button type="button" class="rx-btn secondary small" disabled={status.logOnly || status.disabled} onclick={() => pick('log_only')}>
        Set to log only
      </button>
      <button type="button" class="rx-btn secondary small" disabled={status.disabled} onclick={() => pick('disable')}>
        Disable
      </button>
    </span>
  {/if}
</span>

<style>
  .menu {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0.4rem;
    margin-left: 0.5rem;
    vertical-align: middle;
  }

  .trigger {
    min-height: 2rem;
    padding: 0 0.6rem;
    border: 1px solid var(--rx-border-strong);
    border-radius: 0.4rem;
    background: var(--rx-surface-muted);
    color: var(--rx-text-soft);
    font-size: 0.78rem;
    font-weight: 700;
    cursor: pointer;
  }

  .trigger[aria-expanded='true'] {
    color: var(--rx-accent);
  }

  .trigger:disabled {
    opacity: 0.5;
    cursor: not-allowed;
  }

  .items {
    display: inline-flex;
    flex-wrap: wrap;
    gap: 0.4rem;
  }
</style>
