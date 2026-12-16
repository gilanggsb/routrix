import { createActionState } from '../../dashboard/logic/action-runner';
import {
  exportDatabaseAction,
  extractSettingsFormValues,
  importDatabaseAction,
  loadImportJsonFile,
  saveSettingsFormAction,
  type SettingsFormValues
} from '../logic/settings';
import { fetchProjectedSettings } from '../services/settings-api';

/** Reactive state and actions for gateway settings and database export/import. */
export class SettingsState {
  requireLogin = $state(true);
  mitmSudoConfigured = $state(false);
  settingsForm = $state<SettingsFormValues>({ fallbackStrategy: 'fallback' });
  settingsJsonText = $state('{}');
  exportedJsonText = $state('');
  importJsonText = $state('');
  exportSummary = $state<Record<string, unknown> | null>(null);
  loading = $state(true);
  ui = $state(createActionState());

  loadSettings = async (): Promise<void> => {
    this.loading = true;
    this.ui.errorMsg = '';
    const res = await fetchProjectedSettings();
    this.loading = false;
    this.requireLogin = res.requireLogin;
    this.mitmSudoConfigured = res.mitmSudoConfigured;
    this.settingsForm = extractSettingsFormValues(res.settingsBody);
    this.settingsJsonText = JSON.stringify(res.settingsBody, null, 2);
    if (res.error) this.ui.errorMsg = res.error;
  };

  saveSettings = async (
    values: SettingsFormValues,
    advancedJsonText?: string
  ): Promise<boolean> => {
    return saveSettingsFormAction(this.ui, values, this.loadSettings, advancedJsonText);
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
  };
}
