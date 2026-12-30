<script lang="ts">
  import { Download, Eye, FileJson, KeyRound, Upload } from '@lucide/svelte';
  import Button from '../../dashboard/components/Button.svelte';
  import ModalDialog from '../../dashboard/components/ModalDialog.svelte';
  import StatusBanner from '../../dashboard/ui/StatusBanner.svelte';
  import {
    DATABASE_EXPORT_FILENAME,
    downloadJsonFile,
    summarizeImportCandidate
  } from '../logic/settings-pure';

  interface Props {
    /** True while an export request runs. */
    exporting: boolean;
    /** True while the import runs (full-page lock). */
    importing: boolean;
    /** True while any full-page action (import database, restart) runs. */
    exclusive: boolean;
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
    exporting,
    importing,
    exclusive,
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
  const exportLocked = $derived(exporting || exclusive);
  const importLocked = $derived(importing || exclusive);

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
    if (activeModal === 'export' ? exporting : importing) return;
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
    if (exportLocked) return;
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
    if (exportLocked || !exportedJsonText) return;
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

<section class="settings-section" aria-labelledby="db-heading">
  <h2 id="db-heading" class="settings-kicker">
    <span>Database Backup &amp; Restore</span>
    <span class="settings-kicker-meta">&lt;data-dir&gt;/db/data.sqlite</span>
  </h2>

  <div class="settings-row">
    <div class="settings-row-info">
      <span class="settings-row-label">Download backup</span>
      <p class="settings-row-desc">
        Encrypted snapshot of Routrix providers, keys, combos, and settings.
      </p>
    </div>
    <div class="settings-ctrl">
      <Button variant="secondary" icon={Download} onclick={openExportModal} disabled={exportLocked}>
        Download Backup
      </Button>
    </div>
  </div>

  <div class="settings-row">
    <div class="settings-row-info">
      <span class="settings-row-label">Import backup</span>
      <p class="settings-row-desc">
        Atomic restore from an encrypted Routrix or legacy 9router backup.
      </p>
    </div>
    <div class="settings-ctrl">
      <Button variant="danger" icon={Upload} onclick={openImportModal} disabled={importLocked}>
        Import Backup
      </Button>
    </div>
  </div>
</section>

<ModalDialog
  open={activeModal === 'export'}
  title="Download Backup"
  size={showRawExport ? 'lg' : 'md'}
  onclose={closeModal}
  closeDisabled={exporting}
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
        disabled={exportLocked}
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
        disabled={exportLocked}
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
        disabled={exportLocked}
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
      <Button variant="secondary" disabled={exporting} onclick={closeModal}>Close</Button>
      {#if exportedJsonText}
        <Button
          variant="secondary"
          icon={Eye}
          disabled={exportLocked}
          onclick={() => (showRawExport = !showRawExport)}
        >
          {showRawExport ? 'Hide JSON' : 'View JSON'}
        </Button>
        <Button
          variant="secondary"
          icon={FileJson}
          disabled={exportLocked}
          onclick={handleDownloadExport}
        >
          Save File
        </Button>
      {/if}
      <Button
        type="submit"
        icon={Download}
        loading={exporting}
        loadingLabel="Exporting…"
        disabled={exclusive}
      >
        Export Database
      </Button>
    </div>
  </form>
</ModalDialog>

<ModalDialog
  open={activeModal === 'import'}
  title="Import Backup"
  size="lg"
  onclose={closeModal}
  closeDisabled={importing}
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
        disabled={importLocked}
      />
    </label>

    <div class="rx-field">
      <label for="db-import-json">Or paste JSON payload</label>
      <textarea
        id="db-import-json"
        class="settings-modal-textarea compact"
        placeholder="Paste Routrix export v1/v2 or legacy 9router db.json here..."
        bind:value={importJsonText}
        disabled={importLocked}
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
        disabled={importLocked}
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
          disabled={importLocked}
        />
      </div>
    {/if}

    <div class="rx-actions rx-modal-actions">
      <Button variant="secondary" disabled={importing} onclick={closeModal}>Cancel</Button>
      <Button
        type="submit"
        icon={Upload}
        loading={importing}
        loadingLabel="Importing…"
        disabled={exclusive || !importJsonText.trim()}
      >
        Import Database Atomically
      </Button>
    </div>
  </form>
</ModalDialog>
