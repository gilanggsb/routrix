import { createActionState, type ActionState } from '../../dashboard/logic/action-runner.ts';
import { extractChatPrivacyAccess, saveChatPrivacyAccessAction } from '../../settings/logic/settings.ts';
import { fetchProjectedSettings } from '../../settings/services/settings-api.ts';

export interface ChatPrivacyAccessModel {
  enabled: boolean;
  loading: boolean;
  loadError: string;
  ui: ActionState;
}

export function createChatPrivacyAccessModel(): ChatPrivacyAccessModel {
  return { enabled: false, loading: true, loadError: '', ui: createActionState() };
}

/** Read the saved Playground privacy opt-in. A failed read leaves it off and records the error. */
export async function loadChatPrivacyAccessSetting(model: ChatPrivacyAccessModel): Promise<void> {
  model.loading = true;
  model.loadError = '';
  const res = await fetchProjectedSettings();
  model.enabled = extractChatPrivacyAccess(res.settingsBody);
  model.loadError = res.error;
  model.loading = false;
}

/** Save the opt-in, then reload the saved value. */
export function saveChatPrivacyAccessSetting(
  model: ChatPrivacyAccessModel,
  enabled: boolean
): Promise<boolean> {
  return saveChatPrivacyAccessAction(model.ui, enabled, () => loadChatPrivacyAccessSetting(model));
}
