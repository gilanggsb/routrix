<script lang="ts">
  import { onMount } from 'svelte';
  import { KeyRound } from '@lucide/svelte';
  import ChangePasswordForm from '../../auth/ui/ChangePasswordForm.svelte';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    exportDatabaseAction,
    extractSettingsFormValues,
    importDatabaseAction,
    loadImportJsonFile,
    saveSettingsFormAction,
    type SettingsFormValues
  } from '../logic/settings';
  import { fetchProjectedSettings } from '../services/settings-api';
  import SettingsConfigCard from './SettingsConfigCard.svelte';
  import DatabaseRecoveryCard from './DatabaseRecoveryCard.svelte';
  import './SettingsPage.css';

  let requireLogin = $state(true);
  let mitmSudoConfigured = $state(false);
  let settingsForm: SettingsFormValues = $state({ fallbackStrategy: 'fallback' });
  let settingsJsonText = $state('{}');
  let exportedJsonText = $state('');
  let importJsonText = $state('');
  let exportSummary: Record<string, unknown> | null = $state(null);
  let loading = $state(true);
  let ui = $state(createActionState());

  async function loadSettings() {
    loading = true;
    ui.errorMsg = '';
    const res = await fetchProjectedSettings();
    loading = false;
    requireLogin = res.requireLogin;
    mitmSudoConfigured = res.mitmSudoConfigured;
    settingsForm = extractSettingsFormValues(res.settingsBody);
    settingsJsonText = JSON.stringify(res.settingsBody, null, 2);
    if (res.error) ui.errorMsg = res.error;
  }

  onMount(() => {
    void loadSettings();
  });

  async function handleSaveSettings(
    values: SettingsFormValues,
    advancedJsonText?: string
  ): Promise<boolean> {
    return saveSettingsFormAction(ui, values, loadSettings, advancedJsonText);
  }

  async function handleExport(pwd: string): Promise<boolean> {
    const exported = await exportDatabaseAction(ui, pwd);
    if (!exported) return false;
    exportSummary = exported.summary;
    exportedJsonText = exported.jsonText;
    return true;
  }

  async function handleImport(pwd: string, jsonText: string): Promise<boolean> {
    return importDatabaseAction(ui, pwd, jsonText, loadSettings);
  }

  async function handleLoadFile(file: File): Promise<boolean> {
    const loaded = await loadImportJsonFile(ui, file);
    if (loaded !== null) {
      importJsonText = loaded;
      return true;
    }
    return false;
  }
</script>

<div class="settings-page">
  <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />
  <SettingsConfigCard
    {requireLogin}
    {mitmSudoConfigured}
    initialValues={settingsForm}
    {settingsJsonText}
    {loading}
    busy={ui.busy}
    onsave={handleSaveSettings}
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
    busy={ui.busy}
    modalError={ui.errorMsg}
    modalNotice={ui.notice}
    {exportSummary}
    {exportedJsonText}
    bind:importJsonText
    onclearfeedback={() => {
      ui.errorMsg = '';
      ui.notice = '';
    }}
    onexport={handleExport}
    onimport={handleImport}
    onloadfile={handleLoadFile}
  />
</div>
