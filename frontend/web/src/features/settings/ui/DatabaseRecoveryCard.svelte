<script lang="ts">
  import { Database, Download, Eye, FileJson, KeyRound, Upload } from '@lucide/svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    DATABASE_EXPORT_FILENAME,
    downloadJsonFile,
    summarizeImportCandidate
  } from '../logic/settings-pure';

  interface Props {
    busy: boolean;
    modalError: string;
    modalNotice: string;
    exportSummary: Record<string, unknown> | null;
    exportedJsonText: string;
    importJsonText: string;
    onclearfeedback: () => void;
    onclearexport: () => void;
    onexport: (password: string, passphrase: string, confirmPassphrase: string) => Promise<boolean>;
    onimport: (password: string, jsonText: string, passphrase: string) => Promise<boolean>;
    onloadfile: (file: File) => Promise<boolean>;
  }

  let {
    busy,
    modalError,
    modalNotice,
    exportSummary,
    exportedJsonText,
    importJsonText = $bindable(''),
    onclearfeedback,
    onclearexport,
    onexport,
    onimport,
    onloadfile
  }: Props = $props();

  let activeModal: 'export' | 'import' | null = $state(null);
  let reauthPassword = $state('');
  // Held only while a modal is open. Cleared on submit, close, and open.
  let backupPassphrase = $state('');
  let confirmBackupPassphrase = $state('');
  let loadedFileName = $state('');
  let showRawExport = $state(false);
  let preview = $derived(summarizeImportCandidate(importJsonText));

  function openExportModal() {
    onclearfeedback();
    onclearexport();
    reauthPassword = '';
    backupPassphrase = '';
    confirmBackupPassphrase = '';
    showRawExport = false;
    activeModal = 'export';
  }

  function openImportModal() {
    onclearfeedback();
    reauthPassword = '';
    backupPassphrase = '';
    confirmBackupPassphrase = '';
    activeModal = 'import';
  }

  function closeModal() {
    if (busy) return;
    activeModal = null;
    reauthPassword = '';
    backupPassphrase = '';
    confirmBackupPassphrase = '';
    showRawExport = false;
    onclearexport();
    onclearfeedback();
  }

  async function handleExportSubmit(event: SubmitEvent) {
    event.preventDefault();
    if (busy) return;
    const pwd = reauthPassword;
    const passphrase = backupPassphrase;
    const confirm = confirmBackupPassphrase;
    reauthPassword = '';
    backupPassphrase = '';
    confirmBackupPassphrase = '';
    showRawExport = false;
    await onexport(pwd, passphrase, confirm);
  }

  function handleDownloadExport() {
    if (busy || !exportedJsonText) return;
    downloadJsonFile(DATABASE_EXPORT_FILENAME, exportedJsonText);
    closeModal();
  }

  async function handleFileChange(event: Event) {
    const input = event.currentTarget as HTMLInputElement;
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    const ok = await onloadfile(file);
    loadedFileName = ok ? file.name : '';
  }

  async function handleImportSubmit(event: SubmitEvent) {
    event.preventDefault();
    const pwd = reauthPassword;
    const passphrase = backupPassphrase;
    reauthPassword = '';
    backupPassphrase = '';
    const ok = await onimport(pwd, importJsonText, passphrase);
    if (ok) {
      activeModal = null;
      loadedFileName = '';
    }
  }
</script>

<section class="rx-card" aria-labelledby="db-heading">
  <div class="settings-card-header compact">
    <div class="settings-card-title">
      <Database size={18} class="settings-card-icon" />
      <div>
        <h2 id="db-heading">Database Backup &amp; Restore</h2>
        <p class="rx-muted settings-subtitle">
          Encrypted snapshot backup and atomic restore for Routrix &amp; legacy 9router data.
        </p>
      </div>
    </div>
  </div>

  <div class="backup-location-box">
    <div class="backup-location-label">Database Storage</div>
    <code class="rx-mono backup-location-path">
      &lt;data-dir&gt;/db/data.sqlite · Encrypted SQLite (password confirmation required)
    </code>
  </div>

  <div class="rx-actions backup-root-actions">
    <button class="rx-btn secondary" type="button" onclick={openExportModal} disabled={busy}>
      <Download size={15} />
      <span>Download Backup</span>
    </button>
    <button class="rx-btn secondary" type="button" onclick={openImportModal} disabled={busy}>
      <Upload size={15} />
      <span>Import Backup</span>
    </button>
  </div>
</section>

<ModalDialog
  open={activeModal === 'export'}
  title="Download Backup"
  size={showRawExport ? 'lg' : 'md'}
  onclose={closeModal}
  closeDisabled={busy}
>
  <form class="settings-modal-form" onsubmit={handleExportSubmit}>
    <StatusBanner errorMsg={modalError} notice={modalNotice} />

    <p class="rx-muted settings-modal-hint">
      Confirm your dashboard password and choose a backup passphrase (at least 12 characters).
      The whole backup, including provider keys, is encrypted with it. Without the passphrase the
      backup cannot be restored, so store it safely.
    </p>

    <div class="rx-field">
      <label for="reauth-password">
        <KeyRound size={13} class="inline-label-icon" />
        <span>Dashboard Password</span>
      </label>
      <input
        id="reauth-password"
        type="password"
        autocomplete="current-password"
        placeholder="Enter dashboard password"
        bind:value={reauthPassword}
        disabled={busy}
      />
    </div>

    <div class="rx-field">
      <label for="backup-passphrase">
        <KeyRound size={13} class="inline-label-icon" />
        <span>Backup Passphrase</span>
      </label>
      <input
        id="backup-passphrase"
        type="password"
        autocomplete="new-password"
        placeholder="At least 12 characters"
        bind:value={backupPassphrase}
        disabled={busy}
      />
    </div>

    <div class="rx-field">
      <label for="backup-passphrase-confirm">
        <KeyRound size={13} class="inline-label-icon" />
        <span>Confirm Backup Passphrase</span>
      </label>
      <input
        id="backup-passphrase-confirm"
        type="password"
        autocomplete="new-password"
        placeholder="Re-enter backup passphrase"
        bind:value={confirmBackupPassphrase}
        disabled={busy}
      />
    </div>

    {#if exportSummary}
      <div class="summary-chips" aria-label="Export summary">
        <span class="rx-badge ok">Schema v{String(exportSummary.schemaVersion ?? 2)}</span>
        <span class="rx-badge">{String(exportSummary.providerConnections ?? 0)} connections</span>
        <span class="rx-badge">{String(exportSummary.providerNodes ?? 0)} nodes</span>
        <span class="rx-badge">{String(exportSummary.proxyPools ?? 0)} proxy pools</span>
        <span class="rx-badge">{String(exportSummary.apiKeys ?? 0)} API keys</span>
        <span class="rx-badge">{String(exportSummary.requestDetails ?? 0)} request logs</span>
      </div>

      {#if showRawExport}
        <div class="rx-field">
          <label for="db-export-json">Exported JSON snapshot</label>
          <textarea
            id="db-export-json"
            class="settings-modal-textarea"
            value={exportedJsonText}
            readonly
          ></textarea>
        </div>
      {/if}
    {/if}

    <div class="rx-actions rx-modal-actions">
      <button class="rx-btn secondary" type="button" disabled={busy} onclick={closeModal}>
        Close
      </button>
      {#if exportedJsonText}
        <button
          class="rx-btn secondary"
          type="button"
          disabled={busy}
          onclick={() => (showRawExport = !showRawExport)}
        >
          <Eye size={15} />
          <span>{showRawExport ? 'Hide JSON' : 'View JSON'}</span>
        </button>
        <button
          class="rx-btn secondary"
          type="button"
          disabled={busy}
          onclick={handleDownloadExport}
        >
          <FileJson size={15} />
          <span>Save File</span>
        </button>
      {/if}
      <button class="rx-btn" type="submit" disabled={busy}>
        <Download size={15} />
        <span>Export Database</span>
      </button>
    </div>
  </form>
</ModalDialog>

<ModalDialog
  open={activeModal === 'import'}
  title="Import Backup"
  size="lg"
  onclose={closeModal}
  closeDisabled={busy}
>
  <form class="settings-modal-form" onsubmit={handleImportSubmit}>
    <StatusBanner errorMsg={modalError} notice={modalNotice} />

    <p class="rx-muted settings-modal-hint">
      Upload or paste a Routrix encrypted backup or legacy 9router <code>db.json</code> to restore atomically.
    </p>

    <label class="file-drop-picker" for="db-import-file">
      <Upload size={16} />
      <span>
        {loadedFileName ? `Selected: ${loadedFileName}` : 'Choose JSON backup file (.json)'}
      </span>
      <input
        id="db-import-file"
        class="sr-only-file"
        type="file"
        accept=".json,application/json"
        onchange={handleFileChange}
        disabled={busy}
      />
    </label>

    <div class="rx-field">
      <label for="db-import-json">Or paste JSON payload</label>
      <textarea
        id="db-import-json"
        class="settings-modal-textarea compact"
        placeholder="Paste Routrix export v1/v2 or legacy 9router db.json here..."
        bind:value={importJsonText}
        disabled={busy}
      ></textarea>
    </div>

    {#if importJsonText.trim()}
      <div class="import-preview-meta" aria-label="Import candidate summary">
        {#if preview.valid && preview.counts}
          <span class="rx-badge ok">
            {preview.format === 'legacy-9router'
              ? 'Legacy 9router db.json'
              : preview.format === 'routrix-v2'
                ? 'Routrix Export v2 (encrypted)'
                : 'Routrix Export v1'}
          </span>
          <span class="rx-muted">
            {preview.counts.connections} connections · {preview.counts.nodes} nodes · {preview.counts.keys} keys · {preview.counts.combos} combos · {preview.counts.customModels} models
          </span>
        {:else if preview.error}
          <span class="rx-badge redacted">{preview.error}</span>
        {/if}
      </div>
    {/if}

    <div class="rx-field">
      <label for="reauth-password">
        <KeyRound size={13} class="inline-label-icon" />
        <span>Dashboard Password</span>
      </label>
      <input
        id="reauth-password"
        type="password"
        autocomplete="current-password"
        placeholder="Enter dashboard password to authorize restore"
        bind:value={reauthPassword}
        disabled={busy}
      />
    </div>

    {#if preview.valid && preview.format === 'routrix-v2'}
      <div class="rx-field">
        <label for="backup-passphrase">
          <KeyRound size={13} class="inline-label-icon" />
          <span>Backup Passphrase</span>
        </label>
        <input
          id="backup-passphrase"
          type="password"
          autocomplete="off"
          placeholder="Passphrase used when this backup was created"
          bind:value={backupPassphrase}
          disabled={busy}
        />
      </div>
    {/if}

    <div class="rx-actions rx-modal-actions">
      <button class="rx-btn secondary" type="button" disabled={busy} onclick={closeModal}>
        Cancel
      </button>
      <button class="rx-btn" type="submit" disabled={busy || !importJsonText.trim()}>
        <Upload size={15} />
        <span>Import Database Atomically</span>
      </button>
    </div>
  </form>
</ModalDialog>
