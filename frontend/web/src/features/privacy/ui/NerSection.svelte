<script lang="ts">
  import { onMount } from 'svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import PrivacySection from '../../settings/ui/PrivacySection.svelte';
  import RuleSwitch from '../../settings/ui/RuleSwitch.svelte';
  import type { PrivacyFirewallConfig } from '../../settings/logic/privacy-pure';
  import type { PrivacyWriteResult } from '../../settings/logic/privacy-write-lock';
  import { NER_ADDRESS_CUES_NOTE, NER_MODEL_MISSING_STATUS, nerFailureMessage } from '../logic/ner-format';
  import { createNerState } from '../state/ner-state.svelte';
  import NerConfirmDialog from './NerConfirmDialog.svelte';
  import NerReadyControls from './NerReadyControls.svelte';
  import NerRemoveDialog from './NerRemoveDialog.svelte';

  interface Props {
    policy: PrivacyFirewallConfig;
    /** True only during a full-page settings action (import database, restart). */
    locked?: boolean;
    /** True while any privacyFirewall write is pending (page-level lock). */
    writeLocked?: boolean;
    onsave: (
      update: (current: PrivacyFirewallConfig) => PrivacyFirewallConfig
    ) => Promise<PrivacyWriteResult>;
  }

  let { policy, locked = false, writeLocked = false, onsave }: Props = $props();

  const ner = createNerState({
    policy: () => policy,
    locked: () => locked,
    writeLocked: () => writeLocked,
    onsave: (update) => onsave(update)
  });

  onMount(() => ner.mount());
</script>

<div class="ner-wrap" data-testid="privacy-ner-section">
  <PrivacySection
    id="privacy-ner-heading"
    title="Name and address detection"
    hint="Optional local NER model for person names and addresses. Runs on this server without sending prompts externally."
  >
    {#snippet aside()}
      <span
        class="rx-badge"
        class:ok={ner.badge.tone === 'ok'}
        class:off={ner.badge.tone === 'danger'}
        class:ner-badge-info={ner.badge.tone === 'info'}
        class:ner-badge-warn={ner.badge.tone === 'warn'}
        data-testid="ner-status-badge"
      >
        {ner.badge.label}
      </span>
    {/snippet}

    {#if ner.error}
      <div class="rx-banner error" role="alert" data-testid="ner-error-banner">
        {ner.error}
      </div>
    {/if}

    {#if ner.loading && !ner.status}
      <p class="rx-muted" role="status">Checking name and address model status…</p>
    {:else if ner.status}
      {#if ner.status.state === 'unavailable'}
        <div class="ner-box" role="status">
          <p class="ner-copy">
            {ner.status.reason || 'Name and address detection is not available on this platform.'}
          </p>
        </div>
      {:else if ner.status.state === 'not_installed'}
        <div class="ner-box">
          <p class="ner-copy">
            The local model is not installed yet. Enabling it downloads the pinned model once and
            verifies its SHA-256 checksum.
          </p>
          {#if ner.savedNer.enabled}
            <div class="ner-toggle-row">
              <div class="ner-toggle-meta">
                <strong>Address pattern detection</strong>
                <span class="rx-field-hint" data-testid="ner-model-missing">{NER_MODEL_MISSING_STATUS}</span>
              </div>
              <RuleSwitch
                checked={ner.savedNer.enabled}
                disabled={ner.isWriteBusy}
                label="Toggle name and address detection"
                onchange={(checked) => void ner.toggleEnabled(checked)}
              />
            </div>
          {/if}
          <div class="rx-actions">
            <Button disabled={ner.isBusy} onclick={ner.openConfirmDialog}>
              Enable name and address detection
            </Button>
          </div>
        </div>
      {:else if ner.status.state === 'downloading' || ner.status.state === 'verifying'}
        {@const pct = ner.status.state === 'verifying' ? 100 : ner.progress.percent}
        <div class="ner-box" role="status" aria-live="polite" data-testid="ner-progress-box">
          <div class="ner-progress-head">
            <strong>
              {ner.status.state === 'verifying'
                ? 'Verifying checksum and extracting runtime…'
                : 'Downloading model and runtime…'}
            </strong>
            <span class="rx-mono ner-progress-bytes" data-testid="ner-progress-bytes">
              {ner.status.state === 'verifying' ? '100%' : ner.progress.label}
            </span>
          </div>
          <div
            class="ner-progress-track"
            role="progressbar"
            aria-label="Model download progress"
            aria-valuemin="0"
            aria-valuemax="100"
            aria-valuenow={pct}
          >
            <div class="ner-progress-fill" style:width="{pct}%"></div>
          </div>
          <div class="rx-actions">
            <Button
              variant="secondary"
              disabled={ner.isBusy}
              loading={ner.isRunning('cancel')}
              loadingLabel="Cancelling…"
              onclick={() => void ner.cancelDownload()}
            >
              Cancel
            </Button>
          </div>
        </div>
      {:else if ner.status.state === 'update_available'}
        <div class="ner-box ner-box-warn" role="status">
          <p class="ner-copy">
            <strong>Update available.</strong>
            {#if ner.status.installedVersion && ner.status.version}
              Installed version {ner.status.installedVersion} does not match manifest version
              {ner.status.version}.
            {:else}
              A newer pinned model or runtime version is required.
            {/if}
            Model inference pauses until you install the update.
          </p>
          <div class="rx-actions">
            <Button disabled={ner.isBusy} onclick={ner.openConfirmDialog}>
              Update model
            </Button>
            <Button variant="danger" disabled={ner.isBusy} onclick={ner.openRemoveDialog}>
              Remove model
            </Button>
          </div>
        </div>
      {:else if ner.status.state === 'failed'}
        <div class="rx-banner error ner-failed-banner" role="alert" data-testid="ner-failed-banner">
          <p class="ner-copy">{nerFailureMessage(ner.status.reason)}</p>
          <div class="rx-actions">
            <Button
              variant="secondary"
              disabled={ner.isBusy}
              loading={ner.isRunning('retry')}
              loadingLabel="Retrying…"
              onclick={() => void ner.retryDownload()}
            >
              Retry
            </Button>
          </div>
        </div>
      {:else if ner.status.state === 'ready'}
        <div class="ner-box">
          <NerReadyControls
            model={ner.status.model}
            license={ner.status.license}
            enabled={ner.savedNer.enabled}
            busy={ner.isWriteBusy}
            removeBusy={ner.isBusy}
            saving={ner.isRunning('thresholds')}
            personDraft={ner.personDraft}
            addressDraft={ner.addressDraft}
            errors={ner.thresholdErrors}
            dirty={ner.thresholdsDirty}
            idleUnloadMinutes={ner.savedNer.idleUnloadMinutes}
            concurrency={ner.savedNer.concurrency}
            ontoggle={(checked) => void ner.toggleEnabled(checked)}
            onperson={ner.setPersonDraft}
            onaddress={ner.setAddressDraft}
            onidleunload={(minutes) => void ner.setIdleUnloadMinutes(minutes)}
            onconcurrency={(count) => void ner.setConcurrency(count)}
            onsavethresholds={() => void ner.saveThresholds()}
            onremove={ner.openRemoveDialog}
          />
        </div>
      {/if}
    {/if}

    <p class="rx-field-hint ner-cues-note" data-testid="ner-cues-note">{NER_ADDRESS_CUES_NOTE}</p>
  </PrivacySection>
</div>

<NerConfirmDialog
  open={ner.confirmDialogOpen}
  details={ner.confirmDetails}
  busy={ner.isWriteBusy}
  confirming={ner.isRunning('download')}
  confirmingLabel={ner.downloadLabel}
  onclose={ner.closeConfirmDialog}
  onconfirm={() => void ner.confirmDownload()}
/>

<NerRemoveDialog
  open={ner.removeDialogOpen}
  model={ner.confirmDetails.model}
  busy={ner.isBusy}
  removing={ner.isRunning('remove')}
  onclose={ner.closeRemoveDialog}
  onconfirm={() => void ner.confirmRemove()}
/>

<style>
  .ner-wrap {
    min-width: 0;
  }

  .ner-badge-info {
    border: 1px solid var(--rx-accent);
    background: var(--rx-surface-muted);
    color: var(--rx-accent);
  }

  .ner-badge-warn {
    background: var(--rx-warning-bg);
    color: var(--rx-warning);
  }

  .ner-box {
    display: grid;
    gap: 0.9rem;
    padding: 0.9rem 1rem;
    border: 1px solid var(--rx-border);
    border-radius: 0.55rem;
    background: var(--rx-surface-muted);
    min-width: 0;
  }

  .ner-box-warn {
    border-color: var(--rx-warning);
  }

  .ner-copy {
    margin: 0;
    font-size: 0.9rem;
    line-height: 1.5;
    color: var(--rx-text-soft);
    overflow-wrap: break-word;
  }

  .ner-toggle-row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.75rem 1rem;
    align-items: center;
    justify-content: space-between;
  }

  .ner-toggle-meta {
    display: grid;
    gap: 0.2rem;
    flex: 1 1 16rem;
    min-width: 0;
  }

  .ner-toggle-meta strong {
    color: var(--rx-text);
    font-size: 0.92rem;
  }

  .ner-progress-head {
    display: flex;
    flex-wrap: wrap;
    gap: 0.4rem 0.75rem;
    align-items: baseline;
    justify-content: space-between;
  }

  .ner-progress-head strong {
    color: var(--rx-text);
    font-size: 0.9rem;
  }

  .ner-progress-bytes {
    color: var(--rx-text-muted);
  }

  .ner-progress-track {
    width: 100%;
    height: 0.65rem;
    border-radius: 999px;
    border: 1px solid var(--rx-border);
    background: var(--rx-input-bg);
    overflow: hidden;
  }

  .ner-progress-fill {
    height: 100%;
    background: var(--rx-accent);
    transition: width 150ms ease;
  }

  .ner-failed-banner {
    display: grid;
    gap: 0.75rem;
  }

  .ner-cues-note {
    margin: 0;
  }
</style>
