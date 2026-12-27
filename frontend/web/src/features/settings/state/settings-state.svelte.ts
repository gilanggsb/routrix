import { createActionState, runApiAction } from '../../dashboard/logic/action-runner';
import {
  buildPrivacyFirewallPatch,
  defaultPrivacyFirewall,
  extractPrivacyFirewallConfig,
  type PrivacyFirewallConfig
} from '../logic/privacy-pure';
import {
  DEFAULT_PRICING_SYNC_VALUES,
  exportDatabaseAction,
  extractChatUsageAccess,
  extractPricingSyncValues,
  extractSettingsFormValues,
  importDatabaseAction,
  loadImportJsonFile,
  saveChatUsageAccessAction,
  savePricingSyncAction,
  saveSettingsFormAction,
  triggerPricingSyncAction,
  type PricingSyncFormValues,
  type SettingsFormValues
} from '../logic/settings';
import {
  fetchPricingSyncStatus,
  fetchProjectedSettings,
  fetchMonitoringHistoryStatus,
  clearMonitoringHistory,
  patchPrivacyFirewall,
  patchSettings,
  type PricingSyncStatus,
  type MonitoringHistoryStatus
} from '../services/settings-api';

/** Reactive state and actions for gateway settings, pricing sync, and database export/import. */
export class SettingsState {
  requireLogin = $state(true);
  mitmSudoConfigured = $state(false);
  settingsForm = $state<SettingsFormValues>({ fallbackStrategy: 'fallback' });
  monitoringSettings = $state<Record<string, unknown>>({});
  privacyFirewall = $state<PrivacyFirewallConfig>(defaultPrivacyFirewall());
  privacyError = $state('');
  pricingSyncForm = $state<PricingSyncFormValues>({ ...DEFAULT_PRICING_SYNC_VALUES });
  pricingSyncStatus = $state<PricingSyncStatus | null>(null);
  chatUsageAccess = $state(false);
  monitoringStatus = $state<MonitoringHistoryStatus | null>(null);
  monitoringError = $state('');
  syncingPricing = $state(false);
  settingsJsonText = $state('{}');
  exportedJsonText = $state('');
  importJsonText = $state('');
  exportSummary = $state<Record<string, unknown> | null>(null);
  loading = $state(true);
  ui = $state(createActionState());
  backupUi = $state(createActionState());

  loadSettings = async (): Promise<void> => {
    this.loading = true;
    this.ui.errorMsg = '';
    const [res, syncRes, monitoringRes] = await Promise.all([fetchProjectedSettings(), fetchPricingSyncStatus(), fetchMonitoringHistoryStatus()]);
    this.loading = false;
    this.requireLogin = res.requireLogin;
    this.mitmSudoConfigured = res.mitmSudoConfigured;
    this.settingsForm = extractSettingsFormValues(res.settingsBody);
    this.monitoringSettings = res.settingsBody;
    this.privacyFirewall = extractPrivacyFirewallConfig(res.settingsBody);
    this.pricingSyncForm = extractPricingSyncValues(res.settingsBody);
    this.chatUsageAccess = extractChatUsageAccess(res.settingsBody);
    this.settingsJsonText = JSON.stringify(res.settingsBody, null, 2);
    if (syncRes.ok) this.pricingSyncStatus = syncRes.data;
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
    return saveSettingsFormAction(this.ui, values, this.loadSettings, advancedJsonText);
  };

  savePrivacyFirewall = async (config: PrivacyFirewallConfig): Promise<boolean> => {
    this.privacyError = '';
    const nextConfig = buildPrivacyFirewallPatch(config).privacyFirewall;
    const result = await runApiAction(this.ui, () => patchPrivacyFirewall(nextConfig), {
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
    return result.ok;
  };

  savePricingSync = async (values: PricingSyncFormValues): Promise<boolean> => {
    return savePricingSyncAction(this.ui, values, this.loadSettings);
  };

  saveChatUsageAccess = async (enabled: boolean): Promise<boolean> => {
    return saveChatUsageAccessAction(this.ui, enabled, this.loadSettings);
  };

  saveMonitoringRetention = async (patch: Record<string, number>): Promise<boolean> => {
    const result = await runApiAction(this.ui, () => patchSettings(patch), {
      successNotice: 'Saved monitoring retention settings.',
      onSuccess: this.loadSettings
    });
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
    this.ui.busy = true;
    this.ui.errorMsg = '';
    this.ui.notice = '';
    try {
      const result = await clearMonitoringHistory();
      if (!result.ok) {
        this.ui.errorMsg = result.error;
        return false;
      }
      await this.refreshMonitoring();
      this.ui.notice = 'Monitoring history cleared.';
      return true;
    } finally {
      this.ui.busy = false;
    }
  };

  resetPricingSyncDefaults = async (): Promise<boolean> => {
    return savePricingSyncAction(
      this.ui,
      DEFAULT_PRICING_SYNC_VALUES,
      this.loadSettings,
      'Reset pricing catalog sync settings to defaults.'
    );
  };

  syncPricingNow = async (): Promise<void> => {
    this.syncingPricing = true;
    try {
      const status = await triggerPricingSyncAction(this.ui, this.loadSettings);
      if (status) {
        this.pricingSyncStatus = status;
      }
    } finally {
      this.syncingPricing = false;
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
    const ok = await importDatabaseAction(this.backupUi, pwd, jsonText, passphrase, this.loadSettings);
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
