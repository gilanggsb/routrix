<script lang="ts">
  import { onMount } from 'svelte';
  import { formatApiError } from '../../../lib/api-client';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    exportDatabaseSnapshot,
    fetchProjectedSettings,
    importDatabaseSnapshot,
    patchSettings
  } from '../services/settings-api';
  import SettingsConfigCard from './SettingsConfigCard.svelte';
  import DatabaseRecoveryCard from './DatabaseRecoveryCard.svelte';
  import './SettingsPage.css';

  let requireLogin = $state(true);
  let mitmSudoConfigured = $state(false);
  let settingsJsonText = $state('{}');
  let importJsonText = $state('');
  let exportSummary: Record<string, unknown> | null = $state(null);
  let loading = $state(true);
  let busy = $state(false);
  let errorMsg = $state('');
  let notice = $state('');

  async function loadSettings() {
    loading = true;
    errorMsg = '';
    const res = await fetchProjectedSettings();
    loading = false;
    requireLogin = res.requireLogin;
    mitmSudoConfigured = res.mitmSudoConfigured;
    settingsJsonText = JSON.stringify(res.settingsBody, null, 2);
    if (res.error) errorMsg = res.error;
  }

  onMount(() => {
    void loadSettings();
  });

  async function handleSaveSettings(nextJsonText: string) {
    busy = true;
    errorMsg = '';
    notice = '';

    let parsed: Record<string, unknown>;
    try {
      const candidate = JSON.parse(nextJsonText);
      if (typeof candidate !== 'object' || candidate === null || Array.isArray(candidate)) {
        throw new Error('Settings must be a JSON object.');
      }
      parsed = candidate as Record<string, unknown>;
    } catch (err) {
      busy = false;
      errorMsg = err instanceof Error ? err.message : 'Invalid settings JSON.';
      return;
    }

    const res = await patchSettings(parsed);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = 'Saved non-secret settings patch.';
    await loadSettings();
  }

  async function handleExport(pwd: string) {
    if (!pwd) {
      errorMsg = 'Re-authentication password is required for database export.';
      return;
    }
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await exportDatabaseSnapshot(pwd);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    exportSummary = {
      schemaVersion: res.data.schemaVersion,
      format: res.data.format,
      providerConnections: Array.isArray(res.data.providerConnections)
        ? res.data.providerConnections.length
        : 0,
      providerNodes: Array.isArray(res.data.providerNodes) ? res.data.providerNodes.length : 0,
      proxyPools: Array.isArray(res.data.proxyPools) ? res.data.proxyPools.length : 0,
      apiKeys: Array.isArray(res.data.apiKeys) ? res.data.apiKeys.length : 0,
      requestDetails: Array.isArray(res.data.requestDetails) ? res.data.requestDetails.length : 0
    };
    importJsonText = JSON.stringify(res.data, null, 2);
    notice = 'Exported sealed database bundle after password re-authentication.';
  }

  async function handleImport(pwd: string, jsonText: string) {
    if (!pwd) {
      errorMsg = 'Re-authentication password is required for database import.';
      return;
    }
    let payload: unknown;
    try {
      payload = JSON.parse(jsonText);
    } catch {
      errorMsg = 'Import payload must be valid JSON.';
      return;
    }
    busy = true;
    errorMsg = '';
    notice = '';
    const res = await importDatabaseSnapshot(pwd, payload);
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = 'Imported encrypted database snapshot atomically.';
    await loadSettings();
  }
</script>

<div class="settings-page">
  <StatusBanner {errorMsg} {notice} />
  <SettingsConfigCard
    {requireLogin}
    {mitmSudoConfigured}
    {settingsJsonText}
    {loading}
    {busy}
    onsave={handleSaveSettings}
  />
  <DatabaseRecoveryCard
    {busy}
    {exportSummary}
    bind:importJsonText
    onexport={handleExport}
    onimport={handleImport}
  />
</div>
