<script lang="ts">
  import { onMount } from 'svelte';
  import DashboardShell from '../../../features/dashboard/components/DashboardShell.svelte';
  import { apiRequest, formatApiError } from '../../../lib/api-client';
  import './settings.css';

  let requireLogin: boolean = $state(true);
  let mitmSudoConfigured: boolean = $state(false);
  let settingsJsonText = $state('{}');
  let reauthPassword = $state('');
  let importJsonText = $state('');
  let exportSummary: Record<string, unknown> | null = $state(null);

  let loading = $state(true);
  let busy = $state(false);
  let errorMsg = $state('');
  let notice = $state('');

  async function loadSettings() {
    loading = true;
    errorMsg = '';
    const [reqLoginRes, settingsRes] = await Promise.all([
      apiRequest<{ requireLogin: boolean }>('/api/settings/require-login'),
      apiRequest<Record<string, unknown>>('/api/settings')
    ]);
    loading = false;

    if (reqLoginRes.ok) requireLogin = Boolean(reqLoginRes.data.requireLogin);
    if (settingsRes.ok) {
      mitmSudoConfigured = Boolean(settingsRes.data.mitmSudoConfigured);
      const copy = { ...settingsRes.data };
      delete copy.mitmSudoConfigured;
      settingsJsonText = JSON.stringify(copy, null, 2);
    } else {
      errorMsg = formatApiError(settingsRes);
    }
  }

  onMount(() => {
    void loadSettings();
  });

  async function saveSettings(event: SubmitEvent) {
    event.preventDefault();
    busy = true;
    errorMsg = '';
    notice = '';

    let parsed: Record<string, unknown>;
    try {
      const candidate = JSON.parse(settingsJsonText);
      if (typeof candidate !== 'object' || candidate === null || Array.isArray(candidate)) {
        throw new Error('Settings must be a JSON object.');
      }
      parsed = candidate as Record<string, unknown>;
    } catch (err) {
      busy = false;
      errorMsg = err instanceof Error ? err.message : 'Invalid settings JSON.';
      return;
    }

    const res = await apiRequest<Record<string, unknown>>('/api/settings', {
      method: 'PATCH',
      body: parsed
    });
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = 'Saved non-secret settings patch.';
    await loadSettings();
  }

  async function exportDatabase() {
    const pwd = reauthPassword;
    reauthPassword = '';
    if (!pwd) {
      errorMsg = 'Re-authentication password is required for database export.';
      return;
    }
    busy = true;
    errorMsg = '';
    notice = '';

    const res = await apiRequest<Record<string, unknown>>('/api/settings/database', {
      method: 'GET',
      extraHeaders: { 'x-routrix-reauth-password': pwd },
      allowReauthDenied: true
    });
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

  function downloadExport() {
    if (!importJsonText) return;
    const blob = new Blob([importJsonText], { type: 'application/json' });
    const url = URL.createObjectURL(blob);
    const link = document.createElement('a');
    link.href = url;
    link.download = 'routrix-database-export.json';
    link.click();
    URL.revokeObjectURL(url);
  }

  async function importDatabase(event: SubmitEvent) {
    event.preventDefault();
    const pwd = reauthPassword;
    reauthPassword = '';
    if (!pwd) {
      errorMsg = 'Re-authentication password is required for database import.';
      return;
    }

    let payload: unknown;
    try {
      payload = JSON.parse(importJsonText);
    } catch {
      errorMsg = 'Import payload must be valid JSON.';
      return;
    }

    busy = true;
    errorMsg = '';
    notice = '';
    const res = await apiRequest<{ imported?: boolean }>('/api/settings/database', {
      method: 'POST',
      body: payload,
      extraHeaders: { 'x-routrix-reauth-password': pwd },
      allowReauthDenied: true
    });
    busy = false;
    if (!res.ok) {
      errorMsg = formatApiError(res);
      return;
    }
    notice = 'Imported encrypted database snapshot atomically.';
    await loadSettings();
  }
</script>

<svelte:head>
  <title>Settings &amp; Database | Routrix</title>
</svelte:head>

<DashboardShell
  title="Settings &amp; Database Recovery"
  subtitle="Manage projected settings and execute strict password re-authenticated SQLite export/import."
>
  <div class="settings-page">
    {#if errorMsg}
      <div class="rx-banner error" role="alert">{errorMsg}</div>
    {/if}
    {#if notice}
      <div class="rx-banner success" role="status">{notice}</div>
    {/if}

    <section class="rx-card" aria-labelledby="settings-heading">
      <h2 id="settings-heading">Projected Server Settings</h2>
      <div class="security-flags">
        <span class="rx-badge ok">requireLogin: {String(requireLogin)}</span>
        <span class="rx-badge redacted">mitmSudoConfigured: {String(mitmSudoConfigured)}</span>
      </div>
      {#if loading}
        <p class="rx-muted">Loading settings…</p>
      {:else}
        <form class="rx-form-grid" onsubmit={saveSettings}>
          <div class="rx-field span-all">
            <label for="settings-json">Settings JSON (non-secret fields)</label>
            <textarea id="settings-json" bind:value={settingsJsonText}></textarea>
          </div>
          <div class="rx-actions span-all">
            <button class="rx-btn" type="submit" disabled={busy}>Save Settings</button>
          </div>
        </form>
      {/if}
    </section>

    <section class="rx-card" aria-labelledby="db-heading">
      <h2 id="db-heading">Database Export / Import (Requires Re-authentication)</h2>
      <form class="rx-form-grid" onsubmit={importDatabase}>
        <div class="rx-field span-all">
          <label for="reauth-password">Confirm Dashboard Password (sent via x-routrix-reauth-password)</label>
          <input
            id="reauth-password"
            type="password"
            autocomplete="current-password"
            bind:value={reauthPassword}
          />
        </div>
        <div class="rx-actions span-all">
          <button class="rx-btn secondary" type="button" onclick={exportDatabase} disabled={busy}>
            Export Database
          </button>
          {#if importJsonText}
            <button class="rx-btn secondary" type="button" onclick={downloadExport}>
              Download JSON
            </button>
          {/if}
        </div>
        <div class="rx-field span-all">
          <label for="db-import-json">Database Bundle JSON</label>
          <textarea id="db-import-json" bind:value={importJsonText}></textarea>
        </div>
        <div class="rx-actions span-all">
          <button class="rx-btn" type="submit" disabled={busy || !importJsonText.trim()}>
            Import Database Atomically
          </button>
        </div>
      </form>

      {#if exportSummary}
        <pre class="export-preview" aria-label="Export summary">{JSON.stringify(exportSummary, null, 2)}</pre>
      {/if}
    </section>
  </div>
</DashboardShell>
