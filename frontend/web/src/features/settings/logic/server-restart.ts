import {
  createActionState,
  formatActionError,
  runExclusive,
  type ActionState
} from '../../dashboard/logic/action-runner.ts';
import { pingHealth, restartServer } from '../services/settings-api.ts';

export const RESTART_POLL_INTERVAL_MS = 1000;
/** How long to wait for the server to answer again before showing an error. */
export const RESTART_TIMEOUT_MS = 60_000;
/** If the server is never seen down, trust an answer after this long (a fast restart can fall between polls). */
export const RESTART_MIN_WAIT_MS = 5000;

export interface RestartUiState extends ActionState {
  restarting: boolean;
}

export function createRestartUiState(): RestartUiState {
  return { ...createActionState(), restarting: false };
}

export interface RestartDeps {
  restart: typeof restartServer;
  ping: () => Promise<boolean>;
  sleep: (ms: number) => Promise<void>;
  now: () => number;
}

export const defaultRestartDeps: RestartDeps = {
  restart: restartServer,
  ping: () => pingHealth(),
  sleep: (ms) => new Promise((resolve) => setTimeout(resolve, ms)),
  now: () => Date.now()
};

/**
 * Poll the health route until the server answers again. The old process can still answer for a
 * moment after the request was accepted, so an answer counts only after the server was seen down
 * or the minimum wait passed. Returns false when the timeout runs out.
 */
export async function waitForServerBack(
  deps: Pick<RestartDeps, 'ping' | 'sleep' | 'now'>,
  timeoutMs = RESTART_TIMEOUT_MS,
  minWaitMs = RESTART_MIN_WAIT_MS
): Promise<boolean> {
  const started = deps.now();
  let sawDown = false;
  while (deps.now() - started < timeoutMs) {
    const up = await deps.ping();
    if (!up) sawDown = true;
    if (up && (sawDown || deps.now() - started >= minWaitMs)) return true;
    await deps.sleep(RESTART_POLL_INTERVAL_MS);
  }
  return false;
}

export function restartErrorMessage(result: { status: number; error: string }): string {
  if (result.status === 401) return 'The password is incorrect.';
  if (result.status === 409) return 'A restart is already in progress.';
  if (result.status === 501) return 'This server cannot restart itself.';
  return formatActionError(result);
}

/** Ask for the restart, wait for the server to answer again, then reload the page data. */
export async function restartServerAction(
  ui: RestartUiState,
  password: string,
  onBack: () => Promise<void>,
  deps: RestartDeps = defaultRestartDeps
): Promise<boolean> {
  ui.errorMsg = '';
  ui.notice = '';
  if (!password) {
    ui.errorMsg = 'Enter the dashboard password to restart the server.';
    return false;
  }
  return runExclusive(ui, async () => {
    try {
      const result = await deps.restart(password);
      if (!result.ok) {
        ui.errorMsg = restartErrorMessage(result);
        return false;
      }
      ui.restarting = true;
      const back = await waitForServerBack(deps);
      ui.restarting = false;
      if (!back) {
        ui.errorMsg =
          'The server did not answer within 60 seconds. Check the service or container logs.';
        return false;
      }
      ui.notice = 'Server restarted.';
      await onBack();
      return true;
    } finally {
      ui.restarting = false;
    }
  });
}
