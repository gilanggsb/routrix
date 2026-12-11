<script lang="ts">
  import { onMount } from 'svelte';
  import { createActionState } from '../../dashboard/logic/action-runner';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    exportDatabaseAction,
    importDatabaseAction,
    loadImportJsonFile,
    saveSettingsAction
  } from '../logic/settings';
  import { fetchProjectedSettings } from '../services/settings-api';
  import SettingsConfigCard from './SettingsConfigCard.svelte';
  import DatabaseRecoveryCard from './DatabaseRecoveryCard.svelte';
  import './SettingsPage.css';

  let requireLogin = $state(true);
  let mitmSudoConfigured = $state(false);
  let settingsJsonText = $state('{}');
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
    settingsJsonText = JSON.stringify(res.settingsBody, null, 2);
    if (res.error) ui.errorMsg = res.error;
  }

  onMount(() => {
    void loadSettings();
  });

  async function handleSaveSettings(nextJsonText: string) {
    await saveSettingsAction(ui, nextJsonText, loadSettings);
  }

  async function handleExport(pwd: string) {
    const exported = await exportDatabaseAction(ui, pwd);
    if (!exported) return;
    exportSummary = exported.summary;
    importJsonText = exported.jsonText;
  }

  async function handleImport(pwd: string, jsonText: string) {
    await importDatabaseAction(ui, pwd, jsonText, loadSettings);
  }

  async function handleLoadFile(file: File) {
    const loaded = await loadImportJsonFile(ui, file);
    if (loaded !== null) {
      importJsonText = loaded;
    }
  }
</script>

<div class="settings-page">
  <StatusBanner errorMsg={ui.errorMsg} notice={ui.notice} />
  <SettingsConfigCard
    {requireLogin}
    {mitmSudoConfigured}
    {settingsJsonText}
    {loading}
    busy={ui.busy}
    onsave={handleSaveSettings}
  />
  <DatabaseRecoveryCard
    busy={ui.busy}
    {exportSummary}
    bind:importJsonText
    onexport={handleExport}
    onimport={handleImport}
    onloadfile={handleLoadFile}
  />
</div>
