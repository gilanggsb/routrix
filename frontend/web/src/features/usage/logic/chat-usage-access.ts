import { createActionState, type ActionState } from '../../dashboard/logic/action-runner.ts';
import { extractChatUsageAccess, saveChatUsageAccessAction } from '../../settings/logic/settings.ts';
import { fetchProjectedSettings } from '../../settings/services/settings-api.ts';

export interface ChatUsageAccessModel {
  enabled: boolean;
  loading: boolean;
  loadError: string;
  ui: ActionState;
}

export function createChatUsageAccessModel(): ChatUsageAccessModel {
  return { enabled: false, loading: true, loadError: '', ui: createActionState() };
}

/** Read the saved Playground usage opt-in. A failed read leaves it off and records the error. */
export async function loadChatUsageAccessSetting(model: ChatUsageAccessModel): Promise<void> {
  model.loading = true;
  model.loadError = '';
  const res = await fetchProjectedSettings();
  model.enabled = extractChatUsageAccess(res.settingsBody);
  model.loadError = res.error;
  model.loading = false;
}

/** Save the opt-in, then reload the saved value. */
export function saveChatUsageAccessSetting(
  model: ChatUsageAccessModel,
  enabled: boolean
): Promise<boolean> {
  return saveChatUsageAccessAction(model.ui, enabled, () => loadChatUsageAccessSetting(model));
}
