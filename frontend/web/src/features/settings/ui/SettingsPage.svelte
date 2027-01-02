<script lang="ts">
  import { onMount } from 'svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import ChangePasswordForm from '../../auth/ui/ChangePasswordForm.svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import ErrorToast from '../../dashboard/ui/ErrorToast.svelte';
  import SuccessToast from '../../dashboard/ui/SuccessToast.svelte';
  import { isPending } from '../../dashboard/logic/action-runner';
  import { APP_ROUTES } from '../../../lib/routes';
  import {
    SETTINGS_TABS,
    nextSettingsTab,
    parseSettingsTab,
    settingsTabQuery,
    type SettingsTab
  } from '../logic/settings-tabs';
  import { SettingsState } from '../state/settings-state.svelte';
  import SettingsConfigCard from './SettingsConfigCard.svelte';
  import ChatPermissionsSection from './ChatPermissionsSection.svelte';
  import PricingSyncCard from './PricingSyncCard.svelte';
  import ProbeModelCard from './ProbeModelCard.svelte';
  import DatabaseRecoveryCard from './DatabaseRecoveryCard.svelte';
  import MonitoringRetentionCard from './MonitoringRetentionCard.svelte';
  import UpdateCard from './UpdateCard.svelte';
  import ServerRestartCard from './ServerRestartCard.svelte';
  import './SettingsPage.css';

  const state = new SettingsState();
  // Full-page actions (import database, restart, in-app update) lock the whole page.
  let exclusive = $derived(
    state.backupUi.exclusive || state.restartUi.exclusive || state.applyUi.exclusive
  );
  let toastError = $derived(state.ui.errorMsg);
  let activeTab = $derived(parseSettingsTab(page.url.search));

  function dismissError() {
    if (state.ui.errorMsg === toastError) {
      state.ui.errorMsg = '';
    }
  }

  function selectTab(tab: SettingsTab) {
    if (tab === activeTab) return;
    void goto(`${APP_ROUTES.settings}${settingsTabQuery(tab)}`, {
      replaceState: true
    });
  }

  function handleTabKeydown(event: KeyboardEvent) {
    const next = nextSettingsTab(activeTab, event.key);
    if (!next) return;
    event.preventDefault();
    selectTab(next);
    const target = document.getElementById(`settings-tab-${next}`);
    target?.focus();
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

  <div class="settings-tabs" role="tablist" aria-label="Settings sections">
    {#each SETTINGS_TABS as tab (tab.id)}
      <Button
        unstyled
        id={`settings-tab-${tab.id}`}
        type="button"
        role="tab"
        class="settings-tab rx-btn"
        aria-selected={activeTab === tab.id}
        aria-controls={`settings-panel-${tab.id}`}
        tabindex={activeTab === tab.id ? 0 : -1}
        onclick={() => selectTab(tab.id)}
        onkeydown={handleTabKeydown}
      >
        <span>{tab.label}</span>
        {#if state.dirtyTabs[tab.id]}
          <span class="settings-unsaved-dot" title="Unsaved changes" aria-label="unsaved"></span>
        {/if}
      </Button>
    {/each}
  </div>

  {#if state.loading}
    <div class="settings-skeleton" role="status" aria-label="Loading settings">
      <div class="settings-section">
        <div class="settings-skel-line settings-skel-kicker"></div>
        <div class="settings-row">
          <div class="settings-row-info">
            <div class="settings-skel-line settings-skel-label"></div>
            <div class="settings-skel-line settings-skel-desc"></div>
          </div>
          <div class="settings-ctrl">
            <div class="settings-skel-line settings-skel-ctrl"></div>
          </div>
        </div>
        <div class="settings-row">
          <div class="settings-row-info">
            <div class="settings-skel-line settings-skel-label short"></div>
            <div class="settings-skel-line settings-skel-desc short"></div>
          </div>
          <div class="settings-ctrl">
            <div class="settings-skel-line settings-skel-ctrl"></div>
          </div>
        </div>
      </div>
    </div>
  {:else if activeTab === 'general'}
    <div
      id="settings-panel-general"
      class="settings-tabpanel"
      role="tabpanel"
      aria-labelledby="settings-tab-general"
    >
      <SettingsConfigCard
        requireLogin={state.requireLogin}
        mitmSudoConfigured={state.mitmSudoConfigured}
        bind:draft={state.draftConfig}
        settingsJsonText={state.settingsJsonText}
        ui={state.ui}
        {exclusive}
        onsave={state.saveSettings}
      />
      <ChatPermissionsSection
        chatUsageAccess={state.chatUsageAccess}
        chatPrivacyAccess={state.chatPrivacyAccess}
        ui={state.ui}
        {exclusive}
        onsaveusage={state.saveChatUsageAccess}
        onsaveprivacy={state.saveChatPrivacyAccess}
      />
    </div>
  {:else if activeTab === 'data'}
    <div
      id="settings-panel-data"
      class="settings-tabpanel"
      role="tabpanel"
      aria-labelledby="settings-tab-data"
    >
      <MonitoringRetentionCard
        initialSettings={state.monitoringSettings}
        bind:draft={state.draftMonitoring}
        status={state.monitoringStatus}
        statusError={state.monitoringError}
        ui={state.ui}
        {exclusive}
        onrefresh={state.refreshMonitoring}
        onsave={state.saveMonitoringRetention}
        onclear={state.clearMonitoring}
      />
      <PricingSyncCard
        bind:draft={state.draftPricing}
        status={state.pricingSyncStatus}
        ui={state.ui}
        {exclusive}
        onsave={state.savePricingSync}
        onreset={state.resetPricingSyncDefaults}
        onsync={state.syncPricingNow}
      />
      <ProbeModelCard
        bind:draft={state.draftProbe}
        status={state.probeReferenceStatus}
        ui={state.ui}
        {exclusive}
        onsave={state.saveProbeModel}
        onreset={state.resetProbeModelDefaults}
        onrefresh={state.refreshProbeReferenceNow}
      />
    </div>
  {:else}
    <div
      id="settings-panel-security"
      class="settings-tabpanel"
      role="tabpanel"
      aria-labelledby="settings-tab-security"
    >
      <UpdateCard apply={state.applyUi} {exclusive} />

      <section class="settings-section" aria-labelledby="settings-password-heading">
        <h2 id="settings-password-heading" class="settings-kicker">Dashboard Password</h2>
        <ChangePasswordForm onchanged={() => (state.ui.notice = 'Password changed. Other sessions were signed out.')} />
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

      <ServerRestartCard ui={state.restartUi} {exclusive} onrestarted={state.loadSettings} />
    </div>
  {/if}
</div>
