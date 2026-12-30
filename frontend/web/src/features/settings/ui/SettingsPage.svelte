<script lang="ts">
  import { onMount } from 'svelte';
  import { KeyRound } from '@lucide/svelte';
  import ChangePasswordForm from '../../auth/ui/ChangePasswordForm.svelte';
  import ErrorToast from '../../dashboard/ui/ErrorToast.svelte';
  import SuccessToast from '../../dashboard/ui/SuccessToast.svelte';
  import { isPending } from '../../dashboard/logic/action-runner';
  import { SettingsState } from '../state/settings-state.svelte';
  import SettingsConfigCard from './SettingsConfigCard.svelte';
  import PrivacyLinkCard from './PrivacyLinkCard.svelte';
  import PricingSyncCard from './PricingSyncCard.svelte';
  import DatabaseRecoveryCard from './DatabaseRecoveryCard.svelte';
  import MonitoringRetentionCard from './MonitoringRetentionCard.svelte';
  import ServerRestartCard from './ServerRestartCard.svelte';
  import UpdateCard from './UpdateCard.svelte';
  import './SettingsPage.css';

  const state = new SettingsState();
  // Only full-page actions (import database, restart, update) lock the whole page.
  let exclusive = $derived(
    state.backupUi.exclusive || state.restartUi.exclusive || state.applyUi.exclusive
  );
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
  <SuccessToast message={state.ui.notice} ondismiss={() => (state.ui.notice = '')} />
  <ErrorToast message={toastError} ondismiss={dismissError} />
  {#if state.exclusiveLabel}
    <div class="rx-banner" role="status" aria-live="polite">{state.exclusiveLabel}</div>
  {/if}
  <SettingsConfigCard
    requireLogin={state.requireLogin}
    mitmSudoConfigured={state.mitmSudoConfigured}
    initialValues={state.settingsForm}
    settingsJsonText={state.settingsJsonText}
    loading={state.loading}
    ui={state.ui}
    {exclusive}
    onsave={state.saveSettings}
  />
  <MonitoringRetentionCard
    initialSettings={state.monitoringSettings}
    status={state.monitoringStatus}
    statusError={state.monitoringError}
    loading={state.loading}
    ui={state.ui}
    {exclusive}
    onrefresh={state.refreshMonitoring}
    onsave={state.saveMonitoringRetention}
    onclear={state.clearMonitoring}
  />
  <PrivacyLinkCard />
  <PricingSyncCard
    initialValues={state.pricingSyncForm}
    status={state.pricingSyncStatus}
    loading={state.loading}
    ui={state.ui}
    {exclusive}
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
    exporting={isPending(state.backupUi, 'export:db')}
    importing={state.backupUi.exclusive}
    {exclusive}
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
  <UpdateCard apply={state.applyUi} {exclusive} />
  <ServerRestartCard ui={state.restartUi} {exclusive} onrestarted={state.loadSettings} />
</div>
