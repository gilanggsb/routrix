<script lang="ts">
  import { DATABASE_EXPORT_FILENAME, downloadJsonFile } from '../logic/settings-pure';

  interface Props {
    busy: boolean;
    exportSummary: Record<string, unknown> | null;
    importJsonText: string;
    onexport: (password: string) => Promise<void>;
    onimport: (password: string, jsonText: string) => Promise<void>;
  }

  let { busy, exportSummary, importJsonText = $bindable(''), onexport, onimport }: Props = $props();
  let reauthPassword = $state('');

  function triggerExport() {
    const pwd = reauthPassword;
    reauthPassword = '';
    void onexport(pwd);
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
