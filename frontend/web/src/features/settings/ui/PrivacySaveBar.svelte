<script lang="ts">
  import { RotateCcw, Save } from '@lucide/svelte';
  import { formatPrivacySaveError, unsavedChangesText } from '../logic/privacy-pure';

  interface Props {
    busy: boolean;
    unsavedCount: number;
    /** Message from the last failed save, or the client check. */
    errorMsg: string;
    note: string;
    ondiscard: () => void;
  }

  let { busy, unsavedCount, errorMsg, note, ondiscard }: Props = $props();

  let saveError = $derived(errorMsg ? formatPrivacySaveError(errorMsg) : null);
</script>

<div
  class="save-bar"
  class:sticky={unsavedCount > 0 || saveError !== null}
  data-testid="privacy-save-bar"
>
  {#if saveError}
    <div class="rx-banner error save-error" role="alert" data-testid="privacy-save-error">
      <strong>{saveError.title}.</strong> {saveError.detail}
    </div>
  {/if}
  <p class="rx-muted save-status" role="status" data-testid="privacy-unsaved">
    {unsavedChangesText(unsavedCount)}
    {note}
  </p>
  <div class="rx-actions privacy-actions">
    <button class="rx-btn" type="submit" disabled={busy}>
      <Save size={15} />
      <span>Save privacy settings</span>
    </button>
    <button class="rx-btn secondary" type="button" disabled={busy || unsavedCount === 0} onclick={ondiscard}>
      <RotateCcw size={15} />
      <span>Discard changes</span>
    </button>
  </div>
</div>

<style>
  .save-bar {
    display: grid;
    gap: 0.65rem;
    min-width: 0;
  }

  .save-bar.sticky {
    position: sticky;
    bottom: 0;
    z-index: 5;
    padding: 0.75rem 0.85rem;
    border: 1px solid var(--rx-border-strong);
    border-radius: 0.85rem;
    background: var(--rx-surface-solid);
    box-shadow: 0 -0.5rem 1.5rem rgba(0, 0, 0, 0.35);
  }

  .save-error {
    margin: 0;
    overflow-wrap: anywhere;
  }

  .save-status {
    margin: 0;
  }

  @media (max-width: 640px) {
    .save-bar .privacy-actions {
      display: grid;
      grid-template-columns: minmax(0, 1fr);
      gap: 0.55rem;
      width: 100%;
    }

    .save-bar .privacy-actions .rx-btn {
      width: 100%;
      white-space: normal;
    }
  }
</style>
