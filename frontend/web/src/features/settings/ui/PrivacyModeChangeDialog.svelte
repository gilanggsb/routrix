<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import type { ModeChangeCopy } from '../logic/privacy-pure';

  interface Props {
    open: boolean;
    copy: ModeChangeCopy | null;
    busy: boolean;
    onclose: () => void;
    onconfirm: () => void;
  }

  let { open, copy, busy, onclose, onconfirm }: Props = $props();
</script>

<ModalDialog
  open={open && copy !== null}
  title={copy?.title ?? 'Confirm mode change'}
  size="md"
  {onclose}
  closeDisabled={busy}
>
  {#if copy}
    <div class="settings-modal-form">
      <p class="privacy-dialog-copy" class:danger={copy.danger}>
        {copy.body}
      </p>
      <div class="rx-actions rx-modal-actions">
        <Button variant="secondary" disabled={busy} onclick={onclose}>Cancel</Button>
        <Button
          variant={copy.danger ? 'danger' : 'primary'}
          loading={busy}
          loadingLabel="Saving…"
          onclick={onconfirm}
        >
          {copy.confirmLabel}
        </Button>
      </div>
    </div>
  {/if}
</ModalDialog>

<style>
  .privacy-dialog-copy {
    margin: 0;
    font-size: 0.92rem;
    line-height: 1.55;
    color: var(--rx-text-soft);
  }

  .privacy-dialog-copy.danger {
    color: #ffdce0;
  }
</style>
