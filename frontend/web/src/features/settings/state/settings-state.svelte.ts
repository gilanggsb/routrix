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
  extractPricingSyncValues,
  extractSettingsFormValues,
  importDatabaseAction,
  loadImportJsonFile,
  savePricingSyncAction,
  saveSettingsFormAction,
  triggerPricingSyncAction,
  type PricingSyncFormValues,
  type SettingsFormValues
} from '../logic/settings';
import {
  fetchPricingSyncStatus,
  fetchProjectedSettings,
  patchPrivacyFirewall,
  type PricingSyncStatus
} from '../services/settings-api';

/** Reactive state and actions for gateway settings, pricing sync, and database export/import. */
export class SettingsState {
  requireLogin = $state(true);
  mitmSudoConfigured = $state(false);
  settingsForm = $state<SettingsFormValues>({ fallbackStrategy: 'fallback' });
  privacyFirewall = $state<PrivacyFirewallConfig>(defaultPrivacyFirewall());
  privacyError = $state('');
  pricingSyncForm = $state<PricingSyncFormValues>({ ...DEFAULT_PRICING_SYNC_VALUES });
  pricingSyncStatus = $state<PricingSyncStatus | null>(null);
  syncingPricing = $state(false);
  settingsJsonText = $state('{}');
  exportedJsonText = $state('');
  importJsonText = $state('');
  exportSummary = $state<Record<string, unknown> | null>(null);
  loading = $state(true);
  ui = $state(createActionState());

  loadSettings = async (): Promise<void> => {
    this.loading = true;
    this.ui.errorMsg = '';
    const [res, syncRes] = await Promise.all([fetchProjectedSettings(), fetchPricingSyncStatus()]);
    this.loading = false;
    this.requireLogin = res.requireLogin;
    this.mitmSudoConfigured = res.mitmSudoConfigured;
    this.settingsForm = extractSettingsFormValues(res.settingsBody);
    this.privacyFirewall = extractPrivacyFirewallConfig(res.settingsBody);
    this.pricingSyncForm = extractPricingSyncValues(res.settingsBody);
    this.settingsJsonText = JSON.stringify(res.settingsBody, null, 2);
    if (syncRes.ok) {
      this.pricingSyncStatus = syncRes.data;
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
      this.privacyError = this.ui.errorMsg || 'Failed to save privacy firewall settings.';
    }
    return result.ok;
  };

  savePricingSync = async (values: PricingSyncFormValues): Promise<boolean> => {
    return savePricingSyncAction(this.ui, values, this.loadSettings);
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

  exportDatabase = async (pwd: string, passphrase: string): Promise<boolean> => {
    const exported = await exportDatabaseAction(this.ui, pwd, passphrase);
    if (!exported) return false;
    this.exportSummary = exported.summary;
    this.exportedJsonText = exported.jsonText;
    return true;
  };

  importDatabase = async (
    pwd: string,
    jsonText: string,
    passphrase: string
  ): Promise<boolean> => {
    return importDatabaseAction(this.ui, pwd, jsonText, passphrase, this.loadSettings);
  };

  loadFile = async (file: File): Promise<boolean> => {
    const loaded = await loadImportJsonFile(this.ui, file);
    if (loaded !== null) {
      this.importJsonText = loaded;
      return true;
    }
    return false;
  };

  clearFeedback = (): void => {
    this.ui.errorMsg = '';
    this.ui.notice = '';
    this.privacyError = '';
  };
}
