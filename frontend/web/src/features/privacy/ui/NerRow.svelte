<script lang="ts">
  import { Settings } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import RuleSwitch from '../../settings/ui/RuleSwitch.svelte';
  import type { PrivacyNerConfig } from '../../settings/logic/privacy-types';
  import { NER_ADDRESS_CUES_NOTE, NER_MODEL_MISSING_STATUS, nerFailureMessage } from '../logic/ner-format';
  import type { SensitivityPreset } from '../logic/privacy-summary';
  import type { createNerModelState } from '../state/ner-model-state.svelte';
  import NerModelSettings from './NerModelSettings.svelte';

  interface Props {
    model: ReturnType<typeof createNerModelState>;
    /** Draft NER settings. The Save bar saves them. */
    draft: PrivacyNerConfig;
    onenabled: (enabled: boolean) => void;
    onpreset: (preset: SensitivityPreset) => void;
    onconcurrency: (count: number) => void;
  }

  let { model, draft, onenabled, onpreset, onconcurrency }: Props = $props();

  let tuneOpen = $state(false);
  let status = $derived(model.status);
  let phase = $derived(status?.state);
  const LABEL = 'Also look for names and addresses';
</script>

<div class="ner-row" data-testid="privacy-ner-section">
  <div class="t">
    <b>{LABEL}</b>
    {#if model.loading && !status}
      <span class="rx-field-hint" role="status">Checking the model…</span>
    {:else if phase === 'unavailable'}
      <span class="rx-field-hint" role="status">
        {status?.reason || 'Not available on this platform.'}
      </span>
    {:else if phase === 'not_installed'}
      <span class="rx-field-hint">
        Optional. Needs a small model that runs on this machine, one-time download.
      </span>
      {#if draft.enabled}
        <span class="rx-field-hint" data-testid="ner-model-missing">{NER_MODEL_MISSING_STATUS}</span>
      {/if}
    {:else if phase === 'downloading' || phase === 'verifying'}
      <span class="rx-field-hint" role="status" aria-live="polite">
        {phase === 'verifying' ? 'Verifying checksum and extracting runtime…' : 'Downloading the model.'}
        <span class="rx-mono" data-testid="ner-progress-bytes">
          {phase === 'verifying' ? '100%' : model.progress.label}
        </span>
      </span>
    {:else if phase === 'update_available'}
      <span class="rx-field-hint" role="status">
        Update available. Name and address checks pause until you install it.
      </span>
    {:else if phase === 'failed'}
      <span class="rx-field-hint" role="alert" data-testid="ner-failed-banner">
        {nerFailureMessage(status?.reason)}
      </span>
    {:else if phase === 'ready'}
      <span class="rx-field-hint">
        {draft.enabled ? 'On. Checked on this machine.' : 'Off.'}
      </span>
    {/if}
  </div>

  <div class="actions">
    {#if phase === 'not_installed'}
      {#if draft.enabled}
        <RuleSwitch checked={draft.enabled} disabled={model.isBusy} label={LABEL} onchange={onenabled} />
      {/if}
      <Button size="sm" disabled={model.isBusy} onclick={model.openConfirmDialog}>Download</Button>
    {:else if phase === 'downloading' || phase === 'verifying'}
      <Button
        variant="secondary"
        size="sm"
        disabled={model.isBusy}
        loading={model.isRunning('cancel')}
        loadingLabel="Cancelling…"
        onclick={() => void model.cancelDownload()}
      >
        Cancel
      </Button>
    {:else if phase === 'update_available'}
      <Button size="sm" disabled={model.isBusy} onclick={model.openConfirmDialog}>Update model</Button>
      <Button variant="danger" size="sm" disabled={model.isBusy} onclick={model.openRemoveDialog}>
        Remove model
      </Button>
    {:else if phase === 'failed'}
      <Button
        variant="secondary"
        size="sm"
        disabled={model.isBusy}
        loading={model.isRunning('retry')}
        loadingLabel="Retrying…"
        onclick={() => void model.retryDownload()}
      >
        Retry
      </Button>
    {:else if phase === 'ready'}
      <Button
        variant="secondary"
        size="sm"
        iconOnly
        icon={Settings}
        label="Model settings"
        aria-expanded={tuneOpen}
        onclick={() => (tuneOpen = !tuneOpen)}
      />
      <RuleSwitch checked={draft.enabled} disabled={model.isBusy} label={LABEL} onchange={onenabled} />
    {/if}
  </div>

  {#if phase === 'downloading' || phase === 'verifying'}
    {@const pct = phase === 'verifying' ? 100 : model.progress.percent}
    <div
      class="progress"
      role="progressbar"
      aria-label="Model download progress"
      aria-valuemin="0"
      aria-valuemax="100"
      aria-valuenow={pct}
    >
      <span style:width="{pct}%"></span>
    </div>
  {/if}

  {#if phase === 'ready' && tuneOpen}
    <NerModelSettings
      {draft}
      disabled={model.isBusy}
      {onpreset}
      {onconcurrency}
      onremove={model.openRemoveDialog}
    />
  {/if}

  {#if model.error}
    <div class="rx-banner error full" role="alert" data-testid="ner-error-banner">{model.error}</div>
  {/if}
  <p class="rx-field-hint full" data-testid="ner-cues-note">{NER_ADDRESS_CUES_NOTE}</p>
</div>

<style>
  .ner-row {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem 1rem;
    align-items: center;
    justify-content: space-between;
    max-width: 46rem;
    padding: 0.8rem 0.9rem;
    border: 1px solid var(--rx-border);
    border-radius: 0.6rem;
    background: var(--rx-surface-muted);
    min-width: 0;
  }

  .t {
    display: grid;
    flex: 1 1 18rem;
    gap: 0.1rem;
    min-width: 0;
  }

  .t b {
    color: #fff;
  }

  .actions {
    display: flex;
    gap: 0.5rem;
    align-items: center;
  }

  .full {
    flex-basis: 100%;
    margin: 0;
  }

  .progress {
    flex-basis: 100%;
    height: 0.65rem;
    border: 1px solid var(--rx-border);
    border-radius: 999px;
    background: var(--rx-input-bg);
    overflow: hidden;
  }

  .progress span {
    display: block;
    height: 100%;
    background: var(--rx-accent);
    transition: width 150ms ease;
  }
</style>
