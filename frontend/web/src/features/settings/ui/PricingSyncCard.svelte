<script lang="ts">
  import { RefreshCw, RotateCcw, Save } from '@lucide/svelte';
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
    draft: PricingSyncFormValues;
    status: PricingSyncStatus | null;
    ui: ActionState;
    /** True while a full-page action (import database, restart, update) runs. */
    exclusive: boolean;
    onsave: (values: PricingSyncFormValues) => Promise<boolean>;
    onreset: () => Promise<boolean>;
    onsync: () => Promise<void>;
  }

  let {
    draft = $bindable({ ...DEFAULT_PRICING_SYNC_VALUES }),
    status,
    ui,
    exclusive,
    onsave,
    onreset,
    onsync
  }: Props = $props();

  const saving = $derived(isPending(ui, 'save:pricing-sync'));
  const syncing = $derived(isPending(ui, 'sync:pricing') || Boolean(status?.running));
  const resetting = $derived(isPending(ui, 'reset:pricing'));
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
      pricingSyncEnabled: draft.pricingSyncEnabled,
      pricingSyncIntervalHours: draft.pricingSyncIntervalHours
    });
  }
</script>

<form class="settings-section" aria-labelledby="pricing-sync-heading" onsubmit={handleSubmit}>
  <h2 id="pricing-sync-heading" class="settings-kicker">
    <span>Pricing Catalog Sync</span>
    <span class="settings-kicker-meta" role="status" aria-live="polite">
      {modelCountLabel} · Last synced: {lastSyncedLabel}
    </span>
  </h2>

  {#if status?.lastError}
    <p class="settings-inline-error" role="alert">Last sync error: {status.lastError}</p>
  {/if}

  <div class="settings-row">
    <div class="settings-row-info">
      <label class="settings-row-label" for="pricing-sync-enabled">Background auto-sync</label>
      <p class="settings-row-desc">Conditional ETag refresh from models.dev (fail-silent offline).</p>
    </div>
    <div class="settings-ctrl">
      <select
        id="pricing-sync-enabled"
        value={draft.pricingSyncEnabled ? 'enabled' : 'disabled'}
        onchange={(e) =>
          (draft.pricingSyncEnabled = (e.currentTarget as HTMLSelectElement).value === 'enabled')}
        disabled={isLocked}
      >
        <option value="enabled">Enabled (Default)</option>
        <option value="disabled">Disabled — manual</option>
      </select>
    </div>
  </div>

  <div class="settings-row">
    <div class="settings-row-info">
      <label class="settings-row-label" for="pricing-sync-interval">Resync interval</label>
      <p class="settings-row-desc">How often cached cross-vendor model rates refresh.</p>
    </div>
    <div class="settings-ctrl">
      <select
        id="pricing-sync-interval"
        value={String(draft.pricingSyncIntervalHours)}
        onchange={(e) => {
          const next = Number((e.currentTarget as HTMLSelectElement).value);
          if (next === 6 || next === 12 || next === 24 || next === 168) {
            draft.pricingSyncIntervalHours = next as PricingSyncIntervalHours;
          }
        }}
        disabled={isLocked || !draft.pricingSyncEnabled}
      >
        <option value="6">Every 6 hours</option>
        <option value="12">Every 12 hours</option>
        <option value="24">Every 24 hours (Default)</option>
        <option value="168">Every 7 days</option>
      </select>
    </div>
  </div>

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
      loading={syncing}
      loadingLabel="Syncing…"
      disabled={isLocked}
      onclick={() => void onsync()}
    >
      Sync Now
    </Button>
    <Button
      type="submit"
      icon={Save}
      loading={saving}
      loadingLabel="Saving…"
      disabled={isLocked}
    >
      Save Sync Settings
    </Button>
  </div>
</form>
