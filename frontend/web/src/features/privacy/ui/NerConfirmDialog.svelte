<script lang="ts">
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import type { NerConfirmDetails } from '../logic/ner-format';

  interface Props {
    open: boolean;
    details: NerConfirmDetails;
    busy: boolean;
    /** True while the download starts or runs. */
    confirming?: boolean;
    confirmingLabel?: string;
    onclose: () => void;
    onconfirm: () => void;
  }

  let { open, details, busy, confirming = false, confirmingLabel = 'Starting download…', onclose, onconfirm }: Props = $props();
</script>

<ModalDialog {open} title={details.title} size="md" {onclose} closeDisabled={busy}>
  <div class="settings-modal-form ner-confirm">
    <p class="ner-confirm-copy">
      {#if details.isUpdate}
        A newer pinned model or ONNX Runtime version is available. Routrix will download and verify
        the files in the background before switching to them.
      {:else}
        Routrix does not bundle this model. Confirm below to download and verify the pinned model
        and ONNX Runtime once on this server.
      {/if}
    </p>

    <dl class="ner-confirm-facts">
      <div class="ner-fact-row">
        <dt>Model</dt>
        <dd class="rx-mono">{details.model}</dd>
      </div>
      <div class="ner-fact-row">
        <dt>Download size</dt>
        <dd>{details.downloadSize}</dd>
      </div>
      <div class="ner-fact-row">
        <dt>Disk use</dt>
        <dd>{details.diskUse}</dd>
      </div>
      <div class="ner-fact-row">
        <dt>Expected RAM</dt>
        <dd>{details.expectedRam}</dd>
      </div>
      <div class="ner-fact-row">
        <dt>Scan speed</dt>
        <dd>{details.scanSpeed}</dd>
      </div>
      <div class="ner-fact-row">
        <dt>Privacy</dt>
        <dd>{details.privacyNote}</dd>
      </div>
      <div class="ner-fact-row">
        <dt>Default action</dt>
        <dd>{details.profileNote}</dd>
      </div>
      <div class="ner-fact-row">
        <dt>License</dt>
        <dd>{details.license}</dd>
      </div>
    </dl>

    <div class="rx-actions rx-modal-actions">
      <Button variant="secondary" disabled={busy} onclick={onclose}>
        Cancel
      </Button>
      <Button disabled={busy} loading={confirming} loadingLabel={confirmingLabel} onclick={onconfirm}>
        {details.confirmLabel}
      </Button>
    </div>
  </div>
</ModalDialog>

<style>
  .ner-confirm-copy {
    margin: 0;
    font-size: 0.92rem;
    line-height: 1.55;
    color: var(--rx-text-soft);
  }

  .ner-confirm-facts {
    display: grid;
    gap: 0.55rem;
    margin: 0;
    padding: 0.85rem 1rem;
    border: 1px solid var(--rx-border);
    border-radius: 0.55rem;
    background: var(--rx-surface-muted);
  }

  .ner-fact-row {
    display: grid;
    grid-template-columns: 8rem minmax(0, 1fr);
    gap: 0.5rem;
    align-items: baseline;
  }

  .ner-fact-row dt {
    font-size: 0.82rem;
    font-weight: 700;
    color: var(--rx-text-muted);
  }

  .ner-fact-row dd {
    margin: 0;
    font-size: 0.88rem;
    color: var(--rx-text);
    overflow-wrap: break-word;
  }

  @media (max-width: 520px) {
    .ner-fact-row {
      grid-template-columns: minmax(0, 1fr);
      gap: 0.15rem;
    }
  }
</style>
