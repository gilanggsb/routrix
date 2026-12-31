<script lang="ts">
  import { RefreshCw, RotateCcw, Save } from '@lucide/svelte';
  import { formatUserDateTime } from '../../../lib/datetime';
  import Button from '../../dashboard/components/Button.svelte';
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';
  import {
    DEFAULT_PROBE_MODEL_VALUES,
    type ProbeModelFormValues,
    type ProbeModelSource
  } from '../logic/settings-pure';
  import type { ProbeReferenceStatus } from '../services/settings-api';

  interface Props {
    draft: ProbeModelFormValues;
    status: ProbeReferenceStatus | null;
    ui: ActionState;
    exclusive: boolean;
    onsave: (values: ProbeModelFormValues) => Promise<boolean>;
    onreset: () => Promise<boolean>;
    onrefresh: () => Promise<void>;
  }

  let {
    draft = $bindable({ ...DEFAULT_PROBE_MODEL_VALUES }),
    status,
    ui,
    exclusive,
    onsave,
    onreset,
    onrefresh
  }: Props = $props();

  const saving = $derived(isPending(ui, 'save:probe-model'));
  const refreshing = $derived(isPending(ui, 'refresh:probe-ref') || Boolean(status?.running));
  const resetting = $derived(isPending(ui, 'reset:probe-model'));
  let isLocked = $derived(exclusive || saving || refreshing || resetting);

  let versionLabel = $derived(
    status?.version ? `v:${status.version.slice(0, 8)}` : 'Not cached yet'
  );
  let lastCheckedLabel = $derived(
    status?.lastCheckedAt ? formatUserDateTime(status.lastCheckedAt) : 'Never checked'
  );

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    await onsave({ ...draft });
  }
</script>

<form
  class="settings-section"
  aria-labelledby="probe-model-settings-heading"
  onsubmit={handleSubmit}
  data-testid="probe-model-settings-section"
>
  <h2 id="probe-model-settings-heading" class="settings-kicker">
    <span>Probe Model</span>
    <span class="settings-kicker-meta" role="status" aria-live="polite">
      {versionLabel} · Last checked: {lastCheckedLabel}
    </span>
  </h2>

  {#if status?.lastError}
    <p class="settings-inline-error" role="alert">Last reference error: {status.lastError}</p>
  {/if}

  <div class="settings-row">
    <div class="settings-row-info">
      <label class="settings-row-label" for="probe-model-enabled">Probe feature</label>
      <p class="settings-row-desc">
        When disabled, Probe Model is hidden from the sidebar, /api/probe/* returns 404, and no
        reference downloads occur.
      </p>
    </div>
    <div class="settings-ctrl">
      <select
        id="probe-model-enabled"
        value={draft.enabled ? 'enabled' : 'disabled'}
        onchange={(e) =>
          (draft.enabled = (e.currentTarget as HTMLSelectElement).value === 'enabled')}
        disabled={isLocked}
      >
        <option value="enabled">Enabled (Default)</option>
        <option value="disabled">Disabled</option>
      </select>
    </div>
  </div>

  <div class="settings-row">
    <div class="settings-row-info">
      <label class="settings-row-label" for="probe-daily-check">Daily reference check (00:00 UTC)</label>
      <p class="settings-row-desc">
        Check for updated Dubias fingerprint bundles at 00:00 UTC; re-downloads only if SHA-256
        changes.
      </p>
    </div>
    <div class="settings-ctrl">
      <select
        id="probe-daily-check"
        value={draft.dailyCheck ? 'enabled' : 'disabled'}
        onchange={(e) =>
          (draft.dailyCheck = (e.currentTarget as HTMLSelectElement).value === 'enabled')}
        disabled={isLocked || !draft.enabled}
      >
        <option value="enabled">Enabled (Default)</option>
        <option value="disabled">Disabled — manual</option>
      </select>
    </div>
  </div>

  <div class="settings-row">
    <div class="settings-row-info">
      <label class="settings-row-label" for="probe-reference-source">Reference data source</label>
      <p class="settings-row-desc">
        Choose where Dubias reference data is fetched from or point to a local folder.
      </p>
    </div>
    <div class="settings-ctrl">
      <select
        id="probe-reference-source"
        value={draft.source}
        onchange={(e) =>
          (draft.source = (e.currentTarget as HTMLSelectElement).value as ProbeModelSource)}
        disabled={isLocked || !draft.enabled}
      >
        <option value="ikale">lm.ikale.io (Default)</option>
        <option value="jsdmirror">jsdmirror CDN</option>
        <option value="custom">Custom URL</option>
        <option value="local">Local folder</option>
      </select>
    </div>
  </div>

  {#if draft.source === 'custom'}
    <div class="settings-row">
      <div class="settings-row-info">
        <label class="settings-row-label" for="probe-custom-source-url">Custom source URL</label>
        <p class="settings-row-desc">Public HTTPS/HTTP base URL serving bundle.json and chunks/.</p>
      </div>
      <div class="settings-ctrl">
        <input
          id="probe-custom-source-url"
          type="url"
          bind:value={draft.customSourceUrl}
          placeholder="https://mirror.example.com/dubias/"
          disabled={isLocked || !draft.enabled}
        />
      </div>
    </div>
  {/if}

  {#if draft.source === 'local'}
    <div class="settings-row">
      <div class="settings-row-info">
        <label class="settings-row-label" for="probe-local-dir">Local folder path</label>
        <p class="settings-row-desc">
          Directory containing unified_bank.json and shared_detector.bin.
        </p>
      </div>
      <div class="settings-ctrl">
        <input
          id="probe-local-dir"
          type="text"
          bind:value={draft.localDir}
          placeholder="/path/to/probe-reference"
          disabled={isLocked || !draft.enabled}
        />
      </div>
    </div>
  {/if}

  <div class="settings-foot">
    <Button
      variant="secondary"
      icon={RotateCcw}
      loading={resetting}
      loadingLabel="Resetting…"
      disabled={isLocked}
      onclick={() => void onreset()}
    >
      Reset Defaults
    </Button>
    <Button
      variant="secondary"
      icon={RefreshCw}
      loading={refreshing}
      loadingLabel="Refreshing…"
      disabled={isLocked || !draft.enabled}
      onclick={() => void onrefresh()}
    >
      Refresh Now
    </Button>
    <Button
      type="submit"
      variant="primary"
      icon={Save}
      loading={saving}
      loadingLabel="Saving…"
      disabled={isLocked}
    >
      Save Probe Settings
    </Button>
  </div>
</form>
