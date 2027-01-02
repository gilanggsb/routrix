import { createActionState, runApiAction, runExclusive } from '../../dashboard/logic/action-runner';
import {
  buildPrivacyFirewallPatch,
  defaultPrivacyFirewall,
  extractPrivacyFirewallConfig,
  type PrivacyFirewallConfig
} from '../logic/privacy-pure';
import { isPrivacyWritePending, type PrivacyWriteResult } from '../logic/privacy-write-lock';
import { createRestartUiState } from '../logic/server-restart';
import { createApplyUiState } from '../logic/update-apply';
import {
  DEFAULT_MONITORING_RETENTION,
  extractMonitoringRetentionValues,
  type MonitoringRetentionValues
} from '../logic/monitoring-retention-pure';
import { computeDirtyTabs, type SettingsTab } from '../logic/settings-tabs';
import {
  DEFAULT_PRICING_SYNC_VALUES,
  DEFAULT_PROBE_MODEL_VALUES,
  DEFAULT_SETTINGS_FORM_VALUES,
  buildProbeModelPatch,
  exportDatabaseAction,
  extractChatPrivacyAccess,
  extractChatUsageAccess,
  extractPricingSyncValues,
  extractProbeModelValues,
  extractSettingsFormValues,
  importDatabaseAction,
  loadImportJsonFile,
  saveChatPrivacyAccessAction,
  saveChatUsageAccessAction,
  savePricingSyncAction,
  saveSettingsFormAction,
  triggerPricingSyncAction,
  type PricingSyncFormValues,
  type ProbeModelFormValues,
  type SettingsFormValues
} from '../logic/settings';
import { dashboardSession } from '../../dashboard/state/dashboard-session.svelte';
import {
  fetchPricingSyncStatus,
  fetchProbeReferenceStatus,
  fetchProjectedSettings,
  fetchMonitoringHistoryStatus,
  clearMonitoringHistory,
  patchPrivacyFirewall,
  patchSettings,
  refreshProbeReference,
  type PricingSyncStatus,
  type ProbeReferenceStatus,
  type MonitoringHistoryStatus
} from '../services/settings-api';

/** Reactive state and actions for gateway settings, pricing sync, and database export/import. */
export class SettingsState {
  requireLogin = $state(true);
  mitmSudoConfigured = $state(false);
  chatUsageAccess = $state(false);
  chatPrivacyAccess = $state(false);
  settingsForm = $state<SettingsFormValues>({ ...DEFAULT_SETTINGS_FORM_VALUES });
  monitoringSettings = $state<Record<string, unknown>>({});
  privacyFirewall = $state<PrivacyFirewallConfig>(defaultPrivacyFirewall());
  privacyError = $state('');
  pricingSyncForm = $state<PricingSyncFormValues>({ ...DEFAULT_PRICING_SYNC_VALUES });
  pricingSyncStatus = $state<PricingSyncStatus | null>(null);
  probeModelForm = $state<ProbeModelFormValues>({ ...DEFAULT_PROBE_MODEL_VALUES });
  probeReferenceStatus = $state<ProbeReferenceStatus | null>(null);
  monitoringStatus = $state<MonitoringHistoryStatus | null>(null);
  monitoringError = $state('');
  settingsJsonText = $state('{}');
  draftConfig = $state<SettingsFormValues>({ ...DEFAULT_SETTINGS_FORM_VALUES });
  draftMonitoring = $state<MonitoringRetentionValues>({ ...DEFAULT_MONITORING_RETENTION });
  draftPricing = $state<PricingSyncFormValues>({ ...DEFAULT_PRICING_SYNC_VALUES });
  draftProbe = $state<ProbeModelFormValues>({ ...DEFAULT_PROBE_MODEL_VALUES });
  exportedJsonText = $state('');
  importJsonText = $state('');
  exportSummary = $state<Record<string, unknown> | null>(null);
  loading = $state(true);
  ui = $state(createActionState());
  backupUi = $state(createActionState());
  restartUi = $state(createRestartUiState());
  applyUi = $state(createApplyUiState());

  /** Per-tab unsaved draft flags computed against last loaded/saved server values. */
  dirtyTabs: Record<SettingsTab, boolean> = $derived(
    computeDirtyTabs(
      {
        config: this.settingsForm,
        monitoring: extractMonitoringRetentionValues(this.monitoringSettings),
        pricing: this.pricingSyncForm,
        probe: this.probeModelForm
      },
      {
        config: this.draftConfig,
        monitoring: this.draftMonitoring,
        pricing: this.draftPricing,
        probe: this.draftProbe
      }
    )
  );

  /** Text for the page banner while a full-page action runs, or '' when none runs. */
  exclusiveLabel = $derived(
    this.restartUi.exclusive
      ? 'Restarting server…'
      : this.backupUi.exclusive
        ? 'Importing database…'
        : this.applyUi.exclusive
          ? 'Updating Routrix…'
          : ''
  );

  loadSettings = async (): Promise<void> => {
    this.loading = true;
    this.ui.errorMsg = '';
    const [res, syncRes, monitoringRes, probeRefRes] = await Promise.all([
      fetchProjectedSettings(),
      fetchPricingSyncStatus(),
      fetchMonitoringHistoryStatus(),
      fetchProbeReferenceStatus()
    ]);
    this.loading = false;
    this.requireLogin = res.requireLogin;
    this.mitmSudoConfigured = res.mitmSudoConfigured;
    this.chatUsageAccess = extractChatUsageAccess(res.settingsBody);
    this.chatPrivacyAccess = extractChatPrivacyAccess(res.settingsBody);
    const wasGeneralDirty = this.dirtyTabs.general;
    const savedMon = extractMonitoringRetentionValues(this.monitoringSettings);
    const wasMonitoringDirty =
      this.draftMonitoring.flushMinutes !== savedMon.flushMinutes ||
      this.draftMonitoring.retentionHours !== savedMon.retentionHours;
    const wasPricingDirty =
      this.draftPricing.pricingSyncEnabled !== this.pricingSyncForm.pricingSyncEnabled ||
      this.draftPricing.pricingSyncIntervalHours !== this.pricingSyncForm.pricingSyncIntervalHours;
    const wasProbeDirty =
      this.draftProbe.enabled !== this.probeModelForm.enabled ||
      this.draftProbe.dailyCheck !== this.probeModelForm.dailyCheck ||
      this.draftProbe.source !== this.probeModelForm.source ||
      this.draftProbe.customSourceUrl !== this.probeModelForm.customSourceUrl ||
      this.draftProbe.localDir !== this.probeModelForm.localDir;

    this.settingsForm = extractSettingsFormValues(res.settingsBody);
    this.monitoringSettings = res.settingsBody;
    this.privacyFirewall = extractPrivacyFirewallConfig(res.settingsBody);
    this.pricingSyncForm = extractPricingSyncValues(res.settingsBody);
    this.probeModelForm = extractProbeModelValues(res.settingsBody);
    this.settingsJsonText = JSON.stringify(res.settingsBody, null, 2);

    if (!wasGeneralDirty) this.draftConfig = { ...this.settingsForm };
    if (!wasMonitoringDirty) this.draftMonitoring = extractMonitoringRetentionValues(res.settingsBody);
    if (!wasPricingDirty) this.draftPricing = { ...this.pricingSyncForm };
    if (!wasProbeDirty) this.draftProbe = { ...this.probeModelForm };
    if (syncRes.ok) this.pricingSyncStatus = syncRes.data;
    if (probeRefRes.ok) {
      this.probeReferenceStatus = probeRefRes.data;
      dashboardSession.probeEnabled = probeRefRes.data.enabled;
    } else {
      dashboardSession.probeEnabled = this.probeModelForm.enabled;
    }
    if (monitoringRes.ok) {
      this.monitoringStatus = monitoringRes.data;
      this.monitoringError = '';
    } else {
      this.monitoringStatus = null;
      this.monitoringError = monitoringRes.error || 'Monitoring storage status is unavailable.';
    }
    if (res.error) this.ui.errorMsg = res.error;
  };

  saveSettings = async (
    values: SettingsFormValues,
    advancedJsonText?: string
  ): Promise<boolean> => {
    const ok = await saveSettingsFormAction(this.ui, values, this.loadSettings, advancedJsonText);
    if (ok) this.draftConfig = { ...this.settingsForm };
    return ok;
  };

  saveChatUsageAccess = async (enabled: boolean): Promise<boolean> => {
    return saveChatUsageAccessAction(this.ui, enabled, this.loadSettings);
  };

  saveChatPrivacyAccess = async (enabled: boolean): Promise<boolean> => {
    return saveChatPrivacyAccessAction(this.ui, enabled, this.loadSettings);
  };

  savePrivacyFirewall = async (config: PrivacyFirewallConfig): Promise<PrivacyWriteResult> => {
    // One privacyFirewall write at a time: the server replaces the whole object.
    if (isPrivacyWritePending(this.ui)) return 'blocked';
    this.privacyError = '';
    const nextConfig = buildPrivacyFirewallPatch(config).privacyFirewall;
    const result = await runApiAction(this.ui, 'save:privacy', () => patchPrivacyFirewall(nextConfig), {
      successNotice: 'Saved privacy firewall settings.',
      onSuccess: async () => {
        this.privacyFirewall = nextConfig;
        await this.loadSettings();
      }
    });
    if (!result.ok) {
      this.privacyError = result.errorMsg || 'Failed to save privacy firewall settings.';
      // PrivacyFirewallCard renders privacyError inline; avoid duplicating it in the page ErrorToast.
      this.ui.errorMsg = '';
    }
    return result.ok ? 'saved' : 'failed';
  };

  savePricingSync = async (values: PricingSyncFormValues): Promise<boolean> => {
    const ok = await savePricingSyncAction(this.ui, values, this.loadSettings);
    if (ok) this.draftPricing = { ...this.pricingSyncForm };
    return ok;
  };

  saveMonitoringRetention = async (patch: Record<string, number>): Promise<boolean> => {
    const result = await runApiAction(this.ui, 'save:retention', () => patchSettings(patch), {
      successNotice: 'Saved monitoring retention settings.',
      onSuccess: this.loadSettings
    });
    if (result.ok) {
      this.draftMonitoring = extractMonitoringRetentionValues(this.monitoringSettings);
    }
    return result.ok;
  };

  refreshMonitoring = async (): Promise<void> => {
    const result = await fetchMonitoringHistoryStatus();
    if (result.ok) {
      this.monitoringStatus = result.data;
      this.monitoringError = '';
    } else {
      this.monitoringStatus = null;
      this.monitoringError = result.error || 'Monitoring storage status is unavailable.';
    }
  };

  clearMonitoring = async (): Promise<boolean> => {
    const result = await runApiAction(this.ui, 'clear:monitoring', () => clearMonitoringHistory(), {
      successNotice: 'Monitoring history cleared.',
      onSuccess: this.refreshMonitoring
    });
    return result.ok;
  };

  resetPricingSyncDefaults = async (): Promise<boolean> => {
    const ok = await savePricingSyncAction(
      this.ui,
      DEFAULT_PRICING_SYNC_VALUES,
      this.loadSettings,
      'Reset pricing catalog sync settings to defaults.',
      'reset:pricing'
    );
    if (ok) this.draftPricing = { ...this.pricingSyncForm };
    return ok;
  };

  syncPricingNow = async (): Promise<void> => {
    const status = await triggerPricingSyncAction(this.ui, this.loadSettings);
    if (status) {
      this.pricingSyncStatus = status;
    }
  };

  saveProbeModel = async (values: ProbeModelFormValues): Promise<boolean> => {
    const result = await runApiAction(
      this.ui,
      'save:probe-model',
      () => patchSettings(buildProbeModelPatch(values)),
      {
        successNotice: 'Saved Probe Model settings.',
        onSuccess: this.loadSettings
      }
    );
    if (result.ok) {
      this.draftProbe = { ...this.probeModelForm };
      dashboardSession.probeEnabled = values.enabled;
    }
    return result.ok;
  };

  resetProbeModelDefaults = async (): Promise<boolean> => {
    const result = await runApiAction(
      this.ui,
      'reset:probe-model',
      () => patchSettings(buildProbeModelPatch(DEFAULT_PROBE_MODEL_VALUES)),
      {
        successNotice: 'Reset Probe Model settings to defaults.',
        onSuccess: this.loadSettings
      }
    );
    if (result.ok) {
      this.draftProbe = { ...this.probeModelForm };
      dashboardSession.probeEnabled = DEFAULT_PROBE_MODEL_VALUES.enabled;
    }
    return result.ok;
  };

  refreshProbeReferenceNow = async (): Promise<void> => {
    const result = await runApiAction(
      this.ui,
      'refresh:probe-ref',
      () => refreshProbeReference(),
      {
        successNotice: 'Probe reference data refreshed.',
        onSuccess: this.loadSettings
      }
    );
    if (result.ok && result.data) {
      this.probeReferenceStatus = result.data;
    }
  };

  exportDatabase = async (
    pwd: string,
    passphrase: string,
    confirmPassphrase: string
  ): Promise<boolean> => {
    this.clearExportState();
    const exported = await exportDatabaseAction(this.backupUi, pwd, passphrase, confirmPassphrase);
    if (!exported) return false;
    this.exportSummary = exported.summary;
    this.exportedJsonText = exported.jsonText;
    return true;
  };

  clearExportState = (): void => {
    this.exportSummary = null;
    this.exportedJsonText = '';
  };

  importDatabase = async (
    pwd: string,
    jsonText: string,
    passphrase: string
  ): Promise<boolean> => {
    const ok = await runExclusive(this.backupUi, () =>
      importDatabaseAction(this.backupUi, pwd, jsonText, passphrase, this.loadSettings)
    );
    if (ok && this.backupUi.notice) {
      this.ui.notice = this.backupUi.notice;
    }
    return ok;
  };

  loadFile = async (file: File): Promise<boolean> => {
    const loaded = await loadImportJsonFile(this.backupUi, file);
    if (loaded !== null) {
      this.importJsonText = loaded;
      return true;
    }
    return false;
  };

  clearFeedback = (): void => {
    this.ui.errorMsg = '';
    this.ui.notice = '';
    this.backupUi.errorMsg = '';
    this.backupUi.notice = '';
    this.privacyError = '';
  };
}
