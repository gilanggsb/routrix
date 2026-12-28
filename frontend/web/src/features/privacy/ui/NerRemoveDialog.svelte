<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';

  interface Props {
    open: boolean;
    model: string;
    busy: boolean;
    /** True while the remove runs. */
    removing?: boolean;
    onclose: () => void;
    onconfirm: () => void;
  }

  let { open, model, busy, removing = false, onclose, onconfirm }: Props = $props();
</script>

<ModalDialog {open} title="Remove name and address model" size="md" {onclose} closeDisabled={busy}>
  <div class="settings-modal-form">
    <p class="ner-remove-copy">
      Remove the downloaded model files (<span class="rx-mono">{model}</span>) and runtime library
      from this server? You can download them again later.
    </p>
    <div class="rx-actions rx-modal-actions">
      <Button variant="secondary" disabled={busy} onclick={onclose}>
        Cancel
      </Button>
      <Button variant="danger" disabled={busy} loading={removing} loadingLabel="Removing…" onclick={onconfirm}>
        Remove model
      </Button>
    </div>
  </div>
</ModalDialog>

<style>
  .ner-remove-copy {
    margin: 0;
    font-size: 0.92rem;
    line-height: 1.55;
    color: var(--rx-text-soft);
    overflow-wrap: break-word;
  }
</style>
