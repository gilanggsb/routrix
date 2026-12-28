<script lang="ts">
  import { Database, RefreshCw, RotateCcw, Save } from '@lucide/svelte';
  import { formatUserDateTime } from '../../../lib/datetime';
  import Button from '../../dashboard/components/Button.svelte';
  import { isPending, type ActionState } from '../../dashboard/logic/action-runner';
  import {
    DEFAULT_PRICING_SYNC_VALUES,
    type PricingSyncFormValues,
    type PricingSyncIntervalHours
  } from '../logic/settings-pure';
  import type { PricingSyncStatus } from '../services/settings-api';

  interface Props {
    initialValues: PricingSyncFormValues;
    status: PricingSyncStatus | null;
    loading: boolean;
    ui: ActionState;
    /** True while a full-page action (import database, restart) runs. */
    exclusive: boolean;
    onsave: (values: PricingSyncFormValues) => Promise<boolean>;
    onreset: () => Promise<boolean>;
    onsync: () => Promise<void>;
  }

  let { initialValues, status, loading, ui, exclusive, onsave, onreset, onsync }: Props = $props();

  let enabled = $state(DEFAULT_PRICING_SYNC_VALUES.pricingSyncEnabled);
  let intervalHours = $state<PricingSyncIntervalHours>(
    DEFAULT_PRICING_SYNC_VALUES.pricingSyncIntervalHours
  );

  $effect(() => {
    enabled = initialValues.pricingSyncEnabled;
    intervalHours = initialValues.pricingSyncIntervalHours;
  });

  const saving = $derived(isPending(ui, 'save:pricing-sync'));
  const syncing = $derived(isPending(ui, 'sync:pricing') || Boolean(status?.running));
  const resetting = $derived(isPending(ui, 'reset:pricing'));
  // One pricing action at a time inside this card. Other cards stay free.
  let isLocked = $derived(exclusive || saving || syncing || resetting);
  let lastSyncedLabel = $derived(
    status?.lastSyncedAt ? formatUserDateTime(status.lastSyncedAt) : 'Never synced'
  );
  let modelCountLabel = $derived(
    `${(status?.modelCount ?? 0).toLocaleString('en-US')} cached rates`
  );

  async function handleSubmit(event: SubmitEvent) {
    event.preventDefault();
    await onsave({
      pricingSyncEnabled: enabled,
      pricingSyncIntervalHours: intervalHours
    });
  }
</script>

<section class="rx-card" aria-labelledby="pricing-sync-heading">
  <div class="settings-card-header">
    <div class="settings-card-title">
      <Database size={18} class="settings-card-icon" />
      <div>
        <h2 id="pricing-sync-heading">Pricing Catalog Sync</h2>
        <p class="rx-muted settings-subtitle">
          Sync cross-vendor model rates from models.dev into the local slim cache and backfill zero-cost usage rows.
        </p>
      </div>
    </div>

    <div class="security-flags" aria-label="Pricing catalog status">
      <span class="rx-badge" class:ok={enabled} class:off={!enabled}>
        <span>Auto-Sync: {enabled ? 'On' : 'Manual'}</span>
      </span>
      <span class="rx-badge ok">
        <span>{modelCountLabel}</span>
      </span>
    </div>
  </div>

  {#if loading}
    <p class="rx-muted">Loading pricing catalog status…</p>
  {:else}
    <div class="backup-location-box" role="status" aria-live="polite">
      <span class="backup-location-label">Last synced: {lastSyncedLabel}</span>
      <span class="backup-location-path">
        Source: https://models.dev/api.json (ETag conditional refresh, fail-silent when offline)
      </span>
      {#if status?.lastError}
        <span class="settings-modal-error" role="alert">Last error: {status.lastError}</span>
      {/if}
    </div>

    <form class="settings-form" onsubmit={handleSubmit}>
      <div class="rx-field">
        <label for="pricing-sync-enabled">Background Auto-Sync</label>
        <select
          id="pricing-sync-enabled"
          value={enabled ? 'enabled' : 'disabled'}
          onchange={(e) => (enabled = (e.currentTarget as HTMLSelectElement).value === 'enabled')}
          disabled={isLocked}
        >
          <option value="enabled">Enabled (Default) — refresh automatically in background</option>
          <option value="disabled">Disabled — manual sync only</option>
        </select>
        <span class="rx-field-hint">
          Runs 60 seconds after server start and uses ETag 304 checks so unchanged catalogs use zero bandwidth.
        </span>
      </div>

      <div class="rx-field">
        <label for="pricing-sync-interval">Resync Interval</label>
        <select
          id="pricing-sync-interval"
          value={String(intervalHours)}
          onchange={(e) => {
            const next = Number((e.currentTarget as HTMLSelectElement).value);
            if (next === 6 || next === 12 || next === 24 || next === 168) {
              intervalHours = next;
            }
          }}
          disabled={isLocked || !enabled}
        >
          <option value="6">Every 6 hours</option>
          <option value="12">Every 12 hours</option>
          <option value="24">Every 24 hours (Default)</option>
          <option value="168">Every 7 days</option>
        </select>
        <span class="rx-field-hint">
          Default is 24 hours. Unknown models still fall back to built-in 9router rates and family patterns.
        </span>
      </div>

      <div class="rx-actions">
        <Button
          type="submit"
          icon={Save}
          loading={saving}
          loadingLabel="Saving…"
          disabled={isLocked}
        >
          Save Sync Settings
        </Button>
        <Button
          variant="secondary"
          icon={RefreshCw}
          loading={syncing}
          loadingLabel="Syncing…"
          disabled={isLocked}
          onclick={() => void onsync()}
        >
          Sync Now
        </Button>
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
      </div>
    </form>
  {/if}
</section>
