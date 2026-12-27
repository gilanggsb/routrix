<script lang="ts">
  import { onMount } from 'svelte';
  import { KeyRound } from '@lucide/svelte';
  import ChangePasswordForm from '../../auth/ui/ChangePasswordForm.svelte';
  import ErrorToast from '../../dashboard/ui/ErrorToast.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import { SettingsState } from '../state/settings-state.svelte';
  import SettingsConfigCard from './SettingsConfigCard.svelte';
  import PrivacyLinkCard from './PrivacyLinkCard.svelte';
  import ChatUsageAccessCard from './ChatUsageAccessCard.svelte';
  import PricingSyncCard from './PricingSyncCard.svelte';
  import DatabaseRecoveryCard from './DatabaseRecoveryCard.svelte';
  import MonitoringRetentionCard from './MonitoringRetentionCard.svelte';
  import './SettingsPage.css';

  const state = new SettingsState();
  let busy = $derived(state.ui.busy || state.backupUi.busy);
  let toastError = $derived(state.ui.errorMsg);

  function dismissError() {
    if (state.ui.errorMsg === toastError) {
      state.ui.errorMsg = '';
    }
  }

  onMount(() => {
    void state.loadSettings();
  });
</script>

<div class="settings-page">
  <StatusBanner notice={state.ui.notice} />
  <ErrorToast message={toastError} ondismiss={dismissError} />
  <SettingsConfigCard
    requireLogin={state.requireLogin}
    mitmSudoConfigured={state.mitmSudoConfigured}
    initialValues={state.settingsForm}
    settingsJsonText={state.settingsJsonText}
    loading={state.loading}
    {busy}
    onsave={state.saveSettings}
  />
  <MonitoringRetentionCard
    initialSettings={state.monitoringSettings}
    status={state.monitoringStatus}
    statusError={state.monitoringError}
    loading={state.loading}
    {busy}
    onrefresh={state.refreshMonitoring}
    onsave={state.saveMonitoringRetention}
    onclear={state.clearMonitoring}
  />
  <PrivacyLinkCard />
  <PricingSyncCard
    initialValues={state.pricingSyncForm}
    status={state.pricingSyncStatus}
    loading={state.loading}
    {busy}
    syncing={state.syncingPricing}
    onsave={state.savePricingSync}
    onreset={state.resetPricingSyncDefaults}
    onsync={state.syncPricingNow}
  />
  <ChatUsageAccessCard
    enabled={state.chatUsageAccess}
    loading={state.loading}
    {busy}
    onsave={state.saveChatUsageAccess}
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
    {busy}
    modalError={state.backupUi.errorMsg}
    modalNotice={state.backupUi.notice}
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
