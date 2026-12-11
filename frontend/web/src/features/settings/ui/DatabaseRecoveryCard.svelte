<script lang="ts">
  import {
    DATABASE_EXPORT_FILENAME,
    downloadJsonFile,
    summarizeImportCandidate
  } from '../logic/settings-pure';

  interface Props {
    busy: boolean;
    exportSummary: Record<string, unknown> | null;
    importJsonText: string;
    onexport: (password: string) => Promise<void>;
    onimport: (password: string, jsonText: string) => Promise<void>;
    onloadfile: (file: File) => Promise<void>;
  }

  let {
    busy,
    exportSummary,
    importJsonText = $bindable(''),
    onexport,
    onimport,
    onloadfile
  }: Props = $props();
  let reauthPassword = $state('');
  let preview = $derived(summarizeImportCandidate(importJsonText));

  function triggerExport() {
    const pwd = reauthPassword;
    reauthPassword = '';
    void onexport(pwd);
  }

  async function handleFileChange(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (file) await onloadfile(file);
  }

  async function handleImport(event: SubmitEvent) {
    event.preventDefault();
    const pwd = reauthPassword;
    reauthPassword = '';
    await onimport(pwd, importJsonText);
  }
</script>

<section class="rx-card" aria-labelledby="db-heading">
  <h2 id="db-heading">Database Export / Import (Requires Re-authentication)</h2>
  <form class="rx-form-grid" onsubmit={handleImport}>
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
      <button class="rx-btn secondary" type="button" onclick={triggerExport} disabled={busy}>
        Export Database
      </button>
      {#if importJsonText}
        <button
          class="rx-btn secondary"
          type="button"
          onclick={() => downloadJsonFile(DATABASE_EXPORT_FILENAME, importJsonText)}
        >
          Download JSON
        </button>
      {/if}
    </div>
    <div class="rx-field span-all">
      <label for="db-import-file">Load JSON File (Routrix export v1 or legacy 9router db.json)</label>
      <input
        id="db-import-file"
        type="file"
        accept=".json,application/json"
        onchange={handleFileChange}
        disabled={busy}
      />
    </div>
    <div class="rx-field span-all">
      <label for="db-import-json">Database Bundle JSON (supports Routrix v1 &amp; 9router db.json)</label>
      <textarea id="db-import-json" bind:value={importJsonText}></textarea>
    </div>
    {#if importJsonText.trim()}
      <div class="span-all import-preview-meta" aria-label="Import candidate summary">
        {#if preview.valid && preview.counts}
          <span class="rx-badge ok">
            {preview.format === 'legacy-9router' ? 'Legacy 9router db.json' : 'Routrix Export v1'}
          </span>
          <span class="rx-muted">
            {preview.counts.connections} connections · {preview.counts.nodes} nodes · {preview.counts.keys} keys · {preview.counts.combos} combos · {preview.counts.customModels} custom models
          </span>
        {:else if preview.error}
          <span class="rx-badge redacted">{preview.error}</span>
        {/if}
      </div>
    {/if}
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
