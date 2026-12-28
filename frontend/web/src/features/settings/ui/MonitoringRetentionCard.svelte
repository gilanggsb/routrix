<script lang="ts">
  import { Database, RefreshCw, Save, Trash2 } from '@lucide/svelte';
  import { formatUserDateTime } from '../../../lib/datetime';
  import Button from '../../dashboard/components/Button.svelte';
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';
  import {
    DEFAULT_MONITORING_RETENTION,
    buildMonitoringRetentionPatch,
    extractMonitoringRetentionValues,
    formatMonitoringBytes,
    formatMonitoringStorageStatus,
    needsOffConfirmation,
    type MonitoringFlushMinutes,
    type MonitoringRetentionHours
  } from '../logic/monitoring-retention-pure';
  import type { MonitoringHistoryStatus } from '../services/settings-api';

  let {
    initialSettings,
    status,
    statusError = '',
    loading,
    ui,
    exclusive,
    onrefresh,
    onsave,
    onclear
  }: {
    initialSettings: Record<string, unknown>;
    status: MonitoringHistoryStatus | null;
    statusError?: string;
    loading: boolean;
    ui: ActionState;
    /** True while a full-page action (import database, restart) runs. */
    exclusive: boolean;
    onrefresh: () => Promise<void>;
    onsave: (patch: Record<string, number>) => Promise<boolean>;
    onclear: () => Promise<boolean>;
  } = $props();

  let flushMinutes = $state<MonitoringFlushMinutes>(DEFAULT_MONITORING_RETENTION.flushMinutes);
  let retentionHours = $state<MonitoringRetentionHours>(DEFAULT_MONITORING_RETENTION.retentionHours);
  let savedFlushMinutes = $state<MonitoringFlushMinutes>(DEFAULT_MONITORING_RETENTION.flushMinutes);
  let confirmClear = $state(false);
  let confirmOff = $state(false);

  $effect(() => {
    const values = extractMonitoringRetentionValues(initialSettings);
    savedFlushMinutes = values.flushMinutes;
    flushMinutes = values.flushMinutes;
    retentionHours = values.retentionHours;
    confirmOff = false;
  });

  const saving = $derived(isPending(ui, 'save:retention'));
  const clearing = $derived(isPending(ui, 'clear:monitoring'));
  const locked = $derived(exclusive || loading);
  const formLocked = $derived(locked || saving || clearing);
  const badgeStatus = $derived(status ? status.status : statusError ? 'unavailable' : null);
  const lastSaved = $derived(
    status?.lastSavedAtMs ? formatUserDateTime(new Date(status.lastSavedAtMs).toISOString()) : 'Never'
  );
  const lastCleanup = $derived(
    status?.lastCleanupAtMs ? formatUserDateTime(new Date(status.lastCleanupAtMs).toISOString()) : 'Never'
  );
  const logicalUsage = $derived(
    status
      ? `${formatMonitoringBytes(status.checkpointBytes)} / ${formatMonitoringBytes(status.maxBytes)}`
      : 'Unavailable'
  );
  const actionableError = $derived(status?.error || statusError || '');

  async function save() {
    if (needsOffConfirmation(savedFlushMinutes, flushMinutes) && !confirmOff) {
      confirmOff = true;
      confirmClear = false;
      return;
    }
    confirmOff = false;
    await onsave(buildMonitoringRetentionPatch({ flushMinutes, retentionHours }));
  }

  async function clear() {
    if (!confirmClear) {
      confirmClear = true;
      confirmOff = false;
      return;
    }
    confirmClear = false;
    await onclear();
  }

  function handleFlushChange(event: Event) {
    flushMinutes = Number((event.currentTarget as HTMLSelectElement).value) as MonitoringFlushMinutes;
    if (flushMinutes !== 0) confirmOff = false;
  }
</script>

<section class="rx-card" aria-labelledby="monitoring-retention-heading">
  <div class="settings-card-header">
    <div class="settings-card-title">
      <Database size={18} class="settings-card-icon" />
      <div>
        <h2 id="monitoring-retention-heading">Monitoring history retention</h2>
        <p class="rx-muted settings-subtitle">
          Control the optional on-disk checkpoint for recent live-monitoring history.
        </p>
      </div>
    </div>
    <span
      class="rx-badge"
      class:ok={badgeStatus === 'saved'}
      class:off={badgeStatus === 'off' || badgeStatus === 'unavailable' || badgeStatus === 'error'}
    >
      {formatMonitoringStorageStatus(badgeStatus)}
    </span>
  </div>

  {#if loading}
    <p class="rx-muted" role="status">Loading monitoring storage status…</p>
  {:else}
    <div class="backup-location-box" role="status" aria-live="polite">
      <span class="backup-location-label">
        Recent requests: {status ? `${status.storedRequests} / ${status.capacity}` : 'Unavailable'}
      </span>
      <span class="backup-location-path">
        Logical checkpoint: {logicalUsage} · Last save: {lastSaved} · Last cleanup: {lastCleanup}
      </span>
      {#if actionableError}
        <span class="settings-modal-error" role="alert">
          Monitoring storage issue: {actionableError}
        </span>
      {/if}
    </div>

    <p class="rx-field-hint">
      TTL expires old recent requests by age, while capacity and logical byte limits cap stored size (not SQLite/WAL file size). A crash may lose updates since the last save. Off deletes the disk checkpoint without stopping live monitoring, and Clear never removes billing usage or active requests.
    </p>

    <form
      class="settings-form"
      onsubmit={(event) => {
        event.preventDefault();
        void save();
      }}
    >
      <div class="rx-field">
        <label for="monitoring-flush">Disk save interval</label>
        <select
          id="monitoring-flush"
          value={String(flushMinutes)}
          onchange={handleFlushChange}
          disabled={formLocked}
        >
          <option value="0">Off — live memory only</option>
          <option value="1">Every 1 minute</option>
          <option value="5">Every 5 minutes (Default)</option>
          <option value="15">Every 15 minutes</option>
          <option value="30">Every 30 minutes</option>
          <option value="60">Every 60 minutes</option>
        </select>
      </div>

      <div class="rx-field">
        <label for="monitoring-retention">Recent history TTL</label>
        <select
          id="monitoring-retention"
          value={String(retentionHours)}
          onchange={(e) => {
            retentionHours = Number((e.currentTarget as HTMLSelectElement).value) as MonitoringRetentionHours;
          }}
          disabled={formLocked}
        >
          <option value="1">1 hour</option>
          <option value="6">6 hours</option>
          <option value="12">12 hours</option>
          <option value="24">24 hours (Default)</option>
          <option value="72">3 days</option>
          <option value="168">7 days</option>
        </select>
      </div>

      {#if confirmOff}
        <p class="settings-modal-error" role="alert">
          Turning disk persistence Off deletes the saved checkpoint file entry. Live monitoring stays active in memory.
        </p>
      {/if}

      {#if confirmClear}
        <p class="settings-modal-error" role="alert">
          Clear removes saved and in-memory recent monitoring history. Billing usage and active requests remain intact.
        </p>
      {/if}

      <div class="rx-actions">
        <Button
          type="submit"
          icon={Save}
          loading={saving}
          loadingLabel="Saving…"
          disabled={locked || clearing}
        >
          {confirmOff ? 'Confirm Off' : 'Save retention'}
        </Button>
        {#if confirmOff}
          <Button
            variant="secondary"
            onclick={() => {
              confirmOff = false;
              flushMinutes = savedFlushMinutes;
            }}
            disabled={exclusive}
          >
            Cancel Off
          </Button>
        {/if}
        <Button variant="secondary" icon={RefreshCw} onclick={() => void onrefresh()} disabled={locked}>
          Refresh
        </Button>
        <Button
          variant="danger"
          icon={Trash2}
          loading={clearing}
          loadingLabel="Clearing…"
          onclick={() => void clear()}
          disabled={locked || saving}
        >
          {confirmClear ? 'Confirm clear' : 'Clear history'}
        </Button>
        {#if confirmClear}
          <Button variant="secondary" onclick={() => (confirmClear = false)} disabled={exclusive}>
            Cancel
          </Button>
        {/if}
      </div>
    </form>
  {/if}
</section>
