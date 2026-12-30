<script lang="ts">
  import { RefreshCw, Save, Trash2 } from '@lucide/svelte';
  import { formatUserDateTime } from '../../../lib/datetime';
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';
  import {
    DEFAULT_MONITORING_RETENTION,
    buildMonitoringRetentionPatch,
    extractMonitoringRetentionValues,
    formatMonitoringBytes,
    formatMonitoringStorageStatus,
    needsOffConfirmation,
    type MonitoringFlushMinutes,
    type MonitoringRetentionHours,
    type MonitoringRetentionValues
  } from '../logic/monitoring-retention-pure';
  import type { MonitoringHistoryStatus } from '../services/settings-api';

  let {
    initialSettings,
    draft = $bindable({ ...DEFAULT_MONITORING_RETENTION }),
    status,
    statusError = '',
    ui,
    exclusive,
    onrefresh,
    onsave,
    onclear
  }: {
    initialSettings: Record<string, unknown>;
    draft?: MonitoringRetentionValues;
    status: MonitoringHistoryStatus | null;
    statusError?: string;
    ui: ActionState;
    /** True while a full-page action (import database, restart, update) runs. */
    exclusive: boolean;
    onrefresh: () => Promise<void>;
    onsave: (patch: Record<string, number>) => Promise<boolean>;
    onclear: () => Promise<boolean>;
  } = $props();

  let confirmModal: 'off' | 'clear' | null = $state(null);

  const savedFlushMinutes = $derived(extractMonitoringRetentionValues(initialSettings).flushMinutes);
  const saving = $derived(isPending(ui, 'save:retention'));
  const clearing = $derived(isPending(ui, 'clear:monitoring'));
  const formLocked = $derived(exclusive || saving || clearing);
  const badgeStatus = $derived(status ? status.status : statusError ? 'unavailable' : null);
  const lastSaved = $derived(
    status?.lastSavedAtMs ? formatUserDateTime(new Date(status.lastSavedAtMs).toISOString()) : 'Never'
  );
  const logicalUsage = $derived(
    status
      ? `${formatMonitoringBytes(status.checkpointBytes)} / ${formatMonitoringBytes(status.maxBytes)}`
      : 'Unavailable'
  );
  const actionableError = $derived(status?.error || statusError || '');

  async function handleSaveSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (needsOffConfirmation(savedFlushMinutes, draft.flushMinutes)) {
      confirmModal = 'off';
      return;
    }
    await onsave(buildMonitoringRetentionPatch(draft));
  }

  async function confirmOffSave() {
    const ok = await onsave(buildMonitoringRetentionPatch(draft));
    if (ok) confirmModal = null;
  }

  async function confirmClearHistory() {
    const ok = await onclear();
    if (ok) confirmModal = null;
  }

  function cancelConfirm() {
    if (saving || clearing) return;
    if (confirmModal === 'off') {
      draft.flushMinutes = savedFlushMinutes;
    }
    confirmModal = null;
  }
</script>

<form class="settings-section" aria-labelledby="monitoring-retention-heading" onsubmit={handleSaveSubmit}>
  <h2 id="monitoring-retention-heading" class="settings-kicker">
    <span>Monitoring History Retention</span>
    <span class="settings-kicker-meta" role="status" aria-live="polite">
      {formatMonitoringStorageStatus(badgeStatus)} ·
      {status ? `${status.storedRequests} / ${status.capacity}` : 'Unavailable'} ·
      {logicalUsage} · Last save: {lastSaved}
    </span>
  </h2>

  {#if actionableError}
    <p class="settings-inline-error" role="alert">Monitoring storage issue: {actionableError}</p>
  {/if}

  <div class="settings-row">
    <div class="settings-row-info">
      <label class="settings-row-label" for="monitoring-flush">Disk save interval</label>
      <p class="settings-row-desc">
        Off deletes the disk checkpoint without stopping live memory monitoring.
      </p>
    </div>
    <div class="settings-ctrl">
      <select
        id="monitoring-flush"
        value={String(draft.flushMinutes)}
        onchange={(e) =>
          (draft.flushMinutes = Number((e.currentTarget as HTMLSelectElement).value) as MonitoringFlushMinutes)}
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
  </div>

  <div class="settings-row">
    <div class="settings-row-info">
      <label class="settings-row-label" for="monitoring-retention">Recent history TTL</label>
      <p class="settings-row-desc">Age limit for stored recent requests within byte caps.</p>
    </div>
    <div class="settings-ctrl">
      <select
        id="monitoring-retention"
        value={String(draft.retentionHours)}
        onchange={(e) =>
          (draft.retentionHours = Number((e.currentTarget as HTMLSelectElement).value) as MonitoringRetentionHours)}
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
  </div>

  <div class="settings-foot">
    <Button
      variant="danger"
      icon={Trash2}
      loading={clearing}
      loadingLabel="Clearing…"
      onclick={() => (confirmModal = 'clear')}
      disabled={formLocked}
    >
      Clear history
    </Button>
    <Button variant="secondary" icon={RefreshCw} onclick={() => void onrefresh()} disabled={formLocked}>
      Refresh
    </Button>
    <Button
      type="submit"
      icon={Save}
      loading={saving}
      loadingLabel="Saving…"
      disabled={formLocked}
    >
      Save retention
    </Button>
  </div>
</form>

<ModalDialog
  open={confirmModal !== null}
  title={confirmModal === 'off' ? 'Turn disk persistence Off?' : 'Clear monitoring history?'}
  onclose={cancelConfirm}
  closeDisabled={saving || clearing}
>
  <div class="settings-modal-form">
    {#if confirmModal === 'off'}
      <p class="rx-muted settings-modal-hint">
        Turning disk persistence Off deletes the saved checkpoint file entry. Live monitoring stays
        active in memory.
      </p>
      <div class="rx-actions rx-modal-actions">
        <Button variant="secondary" disabled={saving} onclick={cancelConfirm}>Cancel</Button>
        <Button
          variant="danger"
          icon={Save}
          loading={saving}
          loadingLabel="Saving…"
          onclick={() => void confirmOffSave()}
        >
          Confirm Off
        </Button>
      </div>
    {:else}
      <p class="rx-muted settings-modal-hint">
        Clear removes saved and in-memory recent monitoring history. Billing usage and active
        requests remain intact.
      </p>
      <div class="rx-actions rx-modal-actions">
        <Button variant="secondary" disabled={clearing} onclick={cancelConfirm}>Cancel</Button>
        <Button
          variant="danger"
          icon={Trash2}
          loading={clearing}
          loadingLabel="Clearing…"
          onclick={() => void confirmClearHistory()}
        >
          Confirm clear
        </Button>
      </div>
    {/if}
  </div>
</ModalDialog>
