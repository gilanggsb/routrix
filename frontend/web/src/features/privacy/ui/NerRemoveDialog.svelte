<script lang="ts">
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';

  interface Props {
    open: boolean;
    model: string;
    busy: boolean;
    onclose: () => void;
    onconfirm: () => void;
  }

  let { open, model, busy, onclose, onconfirm }: Props = $props();
</script>

<ModalDialog {open} title="Remove name and address model" size="md" {onclose} closeDisabled={busy}>
  <div class="settings-modal-form">
    <p class="ner-remove-copy">
      Remove the downloaded model files (<span class="rx-mono">{model}</span>) and runtime library
      from this server? You can download them again later.
    </p>
    <div class="rx-actions rx-modal-actions">
      <button class="rx-btn secondary" type="button" disabled={busy} onclick={onclose}>
        Cancel
      </button>
      <button class="rx-btn danger" type="button" disabled={busy} onclick={onconfirm}>
        Remove model
      </button>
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
