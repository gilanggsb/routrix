import { runApiAction, type ActionState } from '../../dashboard/logic/action-runner';
import {
  exportDatabaseSnapshot,
  importDatabaseSnapshot,
  patchSettings
} from '../services/settings-api';
import {
  buildExportSummary,
  parseImportPayload,
  parseSettingsObject
} from './settings-pure';

export * from './settings-pure';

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
  const result = await runApiAction(ui, () => patchSettings(parsed.value), {
    successNotice: 'Saved non-secret settings patch.',
    onSuccess
  });
  return result.ok;
}

/** Export the sealed database bundle after checking re-authentication password presence. */
export async function exportDatabaseAction(
  ui: ActionState,
  password: string
): Promise<{ summary: Record<string, unknown>; jsonText: string } | null> {
  if (!password) {
    ui.errorMsg = 'Re-authentication password is required for database export.';
    ui.notice = '';
    return null;
  }
  const result = await runApiAction(ui, () => exportDatabaseSnapshot(password), {
    successNotice: 'Exported sealed database bundle after password re-authentication.'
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
  const result = await runApiAction(ui, () => importDatabaseSnapshot(password, parsed.value), {
    successNotice: 'Imported encrypted database snapshot atomically.',
    onSuccess
  });
  return result.ok;
}
