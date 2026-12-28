import { isPending, runApiAction, type ActionState } from '../../dashboard/logic/action-runner.ts';
import { clearConsoleLogs } from '../services/console-log-api.ts';

/** Pending key for the Clear log action. */
export const CLEAR_LOG_KEY = 'clear:log';

/** True while the clear request runs. */
export function isClearingLog(ui: ActionState): boolean {
  return isPending(ui, CLEAR_LOG_KEY);
}

/** Clear the server log buffer, then run `onCleared` on success. */
export function clearConsoleLogAction(ui: ActionState, onCleared: () => void) {
  return runApiAction(ui, CLEAR_LOG_KEY, () => clearConsoleLogs(), {
    successNotice: 'Console log cleared.',
    onSuccess: onCleared
  });
}
