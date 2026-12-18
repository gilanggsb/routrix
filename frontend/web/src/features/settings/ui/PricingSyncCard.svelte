<script lang="ts">
  import { Database, RefreshCw, RotateCcw, Save } from '@lucide/svelte';
  import { formatUserDateTime } from '../../../lib/datetime';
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
    busy: boolean;
    syncing: boolean;
    onsave: (values: PricingSyncFormValues) => Promise<boolean>;
    onreset: () => Promise<boolean>;
    onsync: () => Promise<void>;
  }

  let { initialValues, status, loading, busy, syncing, onsave, onreset, onsync }: Props = $props();

  let enabled = $state(DEFAULT_PRICING_SYNC_VALUES.pricingSyncEnabled);
  let intervalHours = $state<PricingSyncIntervalHours>(
    DEFAULT_PRICING_SYNC_VALUES.pricingSyncIntervalHours
  );

  $effect(() => {
    enabled = initialValues.pricingSyncEnabled;
    intervalHours = initialValues.pricingSyncIntervalHours;
  });

  let isLocked = $derived(busy || syncing || Boolean(status?.running));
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
        <button class="rx-btn" type="submit" disabled={isLocked}>
          <Save size={15} />
          <span>Save Sync Settings</span>
        </button>
        <button
          class="rx-btn secondary"
          type="button"
          disabled={isLocked}
          onclick={() => void onsync()}
        >
          <RefreshCw size={15} />
          <span>{syncing || status?.running ? 'Syncing…' : 'Sync Now'}</span>
        </button>
        <button
          class="rx-btn secondary"
          type="button"
          disabled={isLocked}
          onclick={() => void onreset()}
        >
          <RotateCcw size={15} />
          <span>Reset Defaults</span>
        </button>
      </div>
    </form>
  {/if}
</section>
