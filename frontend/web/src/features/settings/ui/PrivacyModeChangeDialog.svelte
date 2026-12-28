<script lang="ts">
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
        <button class="rx-btn secondary" type="button" disabled={busy} onclick={onclose}>
          Cancel
        </button>
        <button
          class="rx-btn"
          class:danger={copy.danger}
          type="button"
          disabled={busy}
          onclick={onconfirm}
        >
          {copy.confirmLabel}
        </button>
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
