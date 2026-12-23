<script lang="ts">
  import { onMount } from 'svelte';
  import { KeyRound } from '@lucide/svelte';
  import ChangePasswordForm from '../../auth/ui/ChangePasswordForm.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { SettingsState } from '../state/settings-state.svelte';
  import SettingsConfigCard from './SettingsConfigCard.svelte';
  import PrivacyFirewallCard from './PrivacyFirewallCard.svelte';
  import PricingSyncCard from './PricingSyncCard.svelte';
  import DatabaseRecoveryCard from './DatabaseRecoveryCard.svelte';
  import MonitoringRetentionCard from './MonitoringRetentionCard.svelte';
  import './SettingsPage.css';

  const state = new SettingsState();

  onMount(() => {
    void state.loadSettings();
  });
</script>

<div class="settings-page">
  <StatusBanner errorMsg={state.ui.errorMsg} notice={state.ui.notice} />
  <SettingsConfigCard
    requireLogin={state.requireLogin}
    mitmSudoConfigured={state.mitmSudoConfigured}
    initialValues={state.settingsForm}
    settingsJsonText={state.settingsJsonText}
    loading={state.loading}
    busy={state.ui.busy}
    onsave={state.saveSettings}
  />
  <MonitoringRetentionCard
    initialSettings={state.monitoringSettings}
    status={state.monitoringStatus}
    statusError={state.monitoringError}
    loading={state.loading}
    busy={state.ui.busy}
    onrefresh={state.refreshMonitoring}
    onsave={state.saveMonitoringRetention}
    onclear={state.clearMonitoring}
  />
  <PrivacyFirewallCard
    initialValues={state.privacyFirewall}
    loading={state.loading}
    busy={state.ui.busy}
    errorMsg={state.privacyError}
    onsave={state.savePrivacyFirewall}
  />
  <PricingSyncCard
    initialValues={state.pricingSyncForm}
    status={state.pricingSyncStatus}
    loading={state.loading}
    busy={state.ui.busy}
    syncing={state.syncingPricing}
    onsave={state.savePricingSync}
    onreset={state.resetPricingSyncDefaults}
    onsync={state.syncPricingNow}
  />
  <section class="rx-card" aria-labelledby="settings-password-heading">
    <div class="settings-card-header">
      <div class="settings-card-title">
        <KeyRound size={18} class="settings-card-icon" />
        <div>
          <h2 id="settings-password-heading">Change password</h2>
          <p class="rx-muted settings-subtitle">
            Replace the dashboard password. Other sessions are signed out.
          </p>
        </div>
      </div>
    </div>
    <ChangePasswordForm />
  </section>
  <DatabaseRecoveryCard
    busy={state.ui.busy}
    modalError={state.ui.errorMsg}
    modalNotice={state.ui.notice}
    exportSummary={state.exportSummary}
    exportedJsonText={state.exportedJsonText}
    bind:importJsonText={state.importJsonText}
    onclearfeedback={state.clearFeedback}
    onclearexport={state.clearExportState}
    onexport={state.exportDatabase}
    onimport={state.importDatabase}
    onloadfile={state.loadFile}
  />
</div>
