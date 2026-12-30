import { runApiAction, type ActionState } from '../../dashboard/logic/action-runner.ts';
import {
  exportDatabaseSnapshot,
  importDatabaseSnapshot,
  patchSettings,
  triggerPricingSync,
  type PricingSyncStatus
} from '../services/settings-api.ts';
import {
  buildExportSummary,
  buildChatPrivacyAccessPatch,
  buildChatUsageAccessPatch,
  buildPricingSyncPatch,
  buildSettingsPatch,
  detectImportBundleFormat,
  isValidBackupPassphrase,
  MAX_IMPORT_FILE_BYTES,
  MIN_BACKUP_PASSPHRASE_LENGTH,
  parseImportPayload,
  parseSettingsObject,
  summarizeImportCandidate,
  validateBackupExportInput,
  type PricingSyncFormValues,
  type SettingsFormValues
} from './settings-pure.ts';

export * from './settings-pure.ts';

/** Save structured settings form fields (plus optional advanced JSON), refreshing on success. */
export async function saveSettingsFormAction(
  ui: ActionState,
  values: SettingsFormValues,
  onSuccess: () => Promise<void>,
  advancedJsonText?: string
): Promise<boolean> {
  const patch = buildSettingsPatch(values, advancedJsonText);
  const key = advancedJsonText === undefined ? 'save:config' : 'save:json';
  if (!patch.ok) {
    ui.errorMsg = patch.error;
    ui.notice = '';
    return false;
  }
  const result = await runApiAction(ui, key, () => patchSettings(patch.value), {
    successNotice: 'Saved server settings.',
    onSuccess
  });
  return result.ok;
}

/** Parse and submit a non-secret settings patch, refreshing state on success. */
export async function saveSettingsAction(
  ui: ActionState,
  nextJsonText: string,
  onSuccess: () => Promise<void>
): Promise<boolean> {
  const parsed = parseSettingsObject(nextJsonText);
  if (!parsed.ok) {
    ui.errorMsg = parsed.error;
    ui.notice = '';
    return false;
  }
  const result = await runApiAction(ui, 'save:json', () => patchSettings(parsed.value), {
    successNotice: 'Saved non-secret settings patch.',
    onSuccess
  });
  return result.ok;
}

/** Export the passphrase-encrypted database bundle after checking password and passphrase confirmation. */
export async function exportDatabaseAction(
  ui: ActionState,
  password: string,
  passphrase: string,
  confirmPassphrase: string
): Promise<{ summary: Record<string, unknown>; jsonText: string } | null> {
  const validationError = validateBackupExportInput(password, passphrase, confirmPassphrase);
  if (validationError) {
    ui.errorMsg = validationError;
    ui.notice = '';
    return null;
  }
  const result = await runApiAction(ui, 'export:db', () => exportDatabaseSnapshot(password, passphrase), {
    successNotice: 'Exported passphrase-encrypted database bundle. Keep the passphrase safe.'
  });
  if (!result.ok || !result.data) return null;
  return {
    summary: buildExportSummary(result.data),
    jsonText: JSON.stringify(result.data, null, 2)
  };
}

/** Validate re-authentication password and JSON bundle, then import atomically. */
export async function importDatabaseAction(
  ui: ActionState,
  password: string,
  jsonText: string,
  passphrase: string,
  onSuccess: () => Promise<void>
): Promise<boolean> {
  if (!password) {
    ui.errorMsg = 'Re-authentication password is required for database import.';
    ui.notice = '';
    return false;
  }
  const parsed = parseImportPayload(jsonText);
  if (!parsed.ok) {
    ui.errorMsg = parsed.error;
    ui.notice = '';
    return false;
  }
  if (detectImportBundleFormat(parsed.value) === 'routrix-v2' && !isValidBackupPassphrase(passphrase)) {
    ui.errorMsg = `Backup passphrase of at least ${MIN_BACKUP_PASSPHRASE_LENGTH} characters is required for this backup.`;
    ui.notice = '';
    return false;
  }
  const result = await runApiAction(ui, 'import:db', () => importDatabaseSnapshot(password, parsed.value, passphrase), {
    successNotice: 'Imported encrypted database snapshot atomically.',
    onSuccess
  });
  return result.ok;
}

/** Read and validate a selected JSON file before populating the DB import textarea. */
export async function loadImportJsonFile(ui: ActionState, file: File): Promise<string | null> {
  ui.errorMsg = '';
  ui.notice = '';
  if (file.size > MAX_IMPORT_FILE_BYTES) {
    ui.errorMsg = 'Selected JSON file exceeds the 32 MiB import limit.';
    return null;
  }
  const text = await file.text();
  const summary = summarizeImportCandidate(text);
  if (!summary.valid) {
    ui.errorMsg = summary.error || 'Selected file does not contain a valid database JSON object.';
    return null;
  }
  const label =
    summary.format === 'legacy-9router'
      ? 'legacy 9router db.json'
      : summary.format === 'routrix-v2'
        ? 'Routrix export v2'
        : 'Routrix export v1';
  ui.notice = `Loaded "${file.name}" (${label}). Enter dashboard password to import.`;
  return text;
}

/** Save pricing catalog sync settings and refresh state. */
export async function savePricingSyncAction(
  ui: ActionState,
  values: PricingSyncFormValues,
  onSuccess: () => Promise<void>,
  successNotice = 'Saved pricing catalog sync settings.',
  key = 'save:pricing-sync'
): Promise<boolean> {
  const result = await runApiAction(ui, key, () => patchSettings(buildPricingSyncPatch(values)), {
    successNotice,
    onSuccess
  });
  return result.ok;
}

/** Save the Playground usage tool opt-in and refresh state. */
export async function saveChatUsageAccessAction(
  ui: ActionState,
  enabled: boolean,
  onSuccess: () => Promise<void>
): Promise<boolean> {
  const result = await runApiAction(ui, 'save:chat-usage', () => patchSettings(buildChatUsageAccessPatch(enabled)), {
    successNotice: enabled
      ? 'Playground can now read usage when you attach it.'
      : 'Playground usage access is off.',
    onSuccess
  });
  return result.ok;
}

/** Save the Playground privacy tools opt-in and refresh state. */
export async function saveChatPrivacyAccessAction(
  ui: ActionState,
  enabled: boolean,
  onSuccess: () => Promise<void>
): Promise<boolean> {
  const result = await runApiAction(ui, 'save:chat-privacy', () => patchSettings(buildChatPrivacyAccessPatch(enabled)), {
    successNotice: enabled
      ? 'Playground can now use the privacy tools when you attach Privacy.'
      : 'Playground privacy access is off.',
    onSuccess
  });
  return result.ok;
}

/** Trigger an immediate pricing catalog sync from models.dev and backfill zero-cost rows. */
export async function triggerPricingSyncAction(
  ui: ActionState,
  onSuccess: () => Promise<void>
): Promise<PricingSyncStatus | null> {
  const result = await runApiAction(ui, 'sync:pricing', () => triggerPricingSync(), {
    successNotice: 'Pricing catalog sync completed.',
    onSuccess
  });
  if (!result.ok || !result.data) return null;
  const status = result.data;
  if (status.lastError) {
    ui.notice = '';
    ui.errorMsg = `Pricing sync failed: ${status.lastError}`;
  } else {
    const backfilled = status.backfilledRows ?? 0;
    ui.notice =
      backfilled > 0
        ? `Synced ${status.modelCount.toLocaleString('en-US')} pricing entries and backfilled ${backfilled} usage rows.`
        : `Synced ${status.modelCount.toLocaleString('en-US')} pricing entries.`;
  }
  return status;
}
