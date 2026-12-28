<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import type { RuleShortcutCopy } from '../logic/rule-shortcut';

  interface Props {
    copy: RuleShortcutCopy | null;
    busy: boolean;
    onclose: () => void;
    onconfirm: () => void;
  }

  let { copy, busy, onclose, onconfirm }: Props = $props();
</script>

<ModalDialog
  open={copy !== null}
  title={copy?.title ?? 'Confirm rule change'}
  size="md"
  {onclose}
  closeDisabled={busy}
>
  {#if copy}
    <div class="settings-modal-form">
      <p class="copy">{copy.body}</p>
      <div class="rx-actions rx-modal-actions">
        <Button variant="secondary" disabled={busy} onclick={onclose}>Cancel</Button>
        <Button disabled={busy} loading={busy} loadingLabel="Saving…" onclick={onconfirm}>
          {copy.confirmLabel}
        </Button>
      </div>
    </div>
  {/if}
</ModalDialog>

<style>
  .copy {
    margin: 0;
    font-size: 0.92rem;
    line-height: 1.55;
    color: var(--rx-text-soft);
    overflow-wrap: anywhere;
  }
</style>
