import {
  createActionState,
  formatActionError,
  type ActionState
} from '../../dashboard/logic/action-runner.ts';
import {
  fetchUpdater,
  requestUpdate,
  type HelperStatus,
  type UpdaterInfo,
  type UpdateStep
} from '../services/settings-api.ts';
import { updateCommand } from './update-check.ts';

export const UPDATE_POLL_INTERVAL_MS = 2000;
/** The helper reports its first step within seconds of the request. */
export const PICKUP_TIMEOUT_MS = 60_000;
/** Without any news. Allows a slow download, the 180 s health wait and a rollback. */
export const LONG_TIMEOUT_MS = 30 * 60_000;
/** A poll that hangs, for example while the server stops, must not stop the polling. */
const POLL_TIMEOUT_MS = 15_000;
const UPDATER_LOG = 'journalctl -u routrix-updater';
const STORE_KEY = 'routrix-update-run';

export interface UpdateOutcome {
  kind: 'succeeded' | 'rolled_back' | 'failed' | 'stalled' | 'signin';
  message: string;
  /** The manual command, when the dashboard gave up waiting. */
  command?: string;
}

/** What tells this run's result apart from an earlier one. */
export interface UpdateRun {
  version: string | null;
  /** The helper status from before the request. */
  baseline: HelperStatus | null;
}

export interface ApplyUiState extends ActionState {
  helper: UpdaterInfo | null;
  loadError: string;
  /** The current step in words, while `exclusive`. */
  progress: string;
  outcome: UpdateOutcome | null;
}

export function createApplyUiState(): ApplyUiState {
  return { ...createActionState(), helper: null, loadError: '', progress: '', outcome: null };
}

export interface ApplyDeps {
  status: typeof fetchUpdater;
  request: typeof requestUpdate;
  sleep: (ms: number, signal: AbortSignal) => Promise<void>;
  now: () => number;
  /** Survives the sign-in that follows the restart of the server. */
  store: {
    load: () => UpdateRun | null;
    save: (run: UpdateRun) => void;
    clear: () => void;
  };
}

function abortableSleep(ms: number, signal: AbortSignal): Promise<void> {
  return new Promise((resolve) => {
    const done = () => {
      clearTimeout(timer);
      signal.removeEventListener('abort', done);
      resolve();
    };
    const timer = setTimeout(done, ms);
    signal.addEventListener('abort', done);
    if (signal.aborted) done();
  });
}

function loadRun(): UpdateRun | null {
  const saved = sessionStorage.getItem(STORE_KEY);
  if (!saved) return null;
  try {
    return JSON.parse(saved) as UpdateRun;
  } catch {
    sessionStorage.removeItem(STORE_KEY);
    return null;
  }
}

export const defaultApplyDeps: ApplyDeps = {
  status: fetchUpdater,
  request: requestUpdate,
  sleep: abortableSleep,
  now: () => Date.now(),
  store: {
    load: loadRun,
    save: (run) => sessionStorage.setItem(STORE_KEY, JSON.stringify(run)),
    clear: () => sessionStorage.removeItem(STORE_KEY)
  }
};

const STEP_TEXT: Record<UpdateStep, string> = {
  check: 'Checking for the new release.',
  verify: 'Verifying the release signature.',
  download: 'Downloading the new version. This can take a while.',
  backup: 'Stopping the server and backing up its data.',
  start: 'Starting the new version.',
  rollback: 'The new version failed. Restoring the previous version.'
};

const WAITING_TEXT = 'Waiting for the update helper to start.';
const DOWN_TEXT = 'The server is not answering while it updates. This page keeps checking.';

function stepText(status: HelperStatus | null): string {
  return status?.state === 'running' && status.step ? STEP_TEXT[status.step] : WAITING_TEXT;
}

/**
 * True when the status was written after the request. Times come from the server
 * only, so the browser clock does not matter. Without a baseline, only a run
 * seen as running counts.
 */
function isNewer(status: HelperStatus, baseline: HelperStatus | null, seen: boolean): boolean {
  if (!baseline) return seen || status.state === 'running';
  return (
    status.updatedAt >= baseline.updatedAt && JSON.stringify(status) !== JSON.stringify(baseline)
  );
}

function finalOutcome(status: HelperStatus): UpdateOutcome | null {
  if (status.state === 'succeeded') {
    const version = status.to ? `version ${status.to}` : 'the new version';
    return {
      kind: 'succeeded',
      message: `Updated to ${version}. Reload the page to use the new dashboard.`
    };
  }
  if (status.state === 'failed' || status.state === 'rolled_back') {
    return { kind: status.state, message: status.message };
  }
  return null;
}

function stalled(reason: string, version: string | null): UpdateOutcome {
  return {
    kind: 'stalled',
    message: `${reason} Check the log on the server with ${UPDATER_LOG}. If the helper is not running, update by hand in your deploy folder.`,
    command: updateCommand(version ?? '<version>')
  };
}

async function poll(deps: ApplyDeps, signal: AbortSignal): ReturnType<typeof fetchUpdater> {
  const answered = new AbortController();
  const stop = AbortSignal.any([signal, answered.signal]);
  const giveUp = abortableSleep(POLL_TIMEOUT_MS, stop).then(() => ({
    ok: false as const,
    status: 0,
    error: 'No answer.'
  }));
  try {
    return await Promise.race([deps.status(), giveUp]);
  } finally {
    answered.abort();
  }
}

/** Follow one run until its result, a timeout, a lost session or `signal`. */
export async function watchUpdate(
  ui: ApplyUiState,
  run: UpdateRun,
  signal: AbortSignal,
  deps: ApplyDeps = defaultApplyDeps
): Promise<void> {
  const { baseline } = run;
  const started = deps.now();
  let changedAt = started;
  let last = JSON.stringify(baseline);
  let seen = baseline?.state === 'running';
  let { version } = run;
  ui.exclusive = true;
  ui.outcome = null;
  ui.progress = stepText(baseline);

  const finish = (outcome: UpdateOutcome) => {
    // Kept after a lost session, to show the result after the next sign-in.
    if (outcome.kind !== 'signin') deps.store.clear();
    ui.outcome = outcome;
    ui.exclusive = false;
    ui.progress = '';
  };

  while (!signal.aborted) {
    const res = await poll(deps, signal);
    if (signal.aborted) return;
    if (res.ok) {
      const status = res.data.status;
      if (status && isNewer(status, baseline, seen)) {
        seen = true;
        version = status.to ?? version;
        const outcome = finalOutcome(status);
        if (outcome) return finish(outcome);
        ui.progress = stepText(status);
        if (JSON.stringify(status) !== last) changedAt = deps.now();
        last = JSON.stringify(status);
      }
      if (!seen && deps.now() - started >= PICKUP_TIMEOUT_MS) {
        return finish(stalled('The update helper has not started the update.', version));
      }
    } else if (res.status === 401) {
      return finish({ kind: 'signin', message: 'Sign in again to see the result of the update.' });
    } else {
      ui.progress = DOWN_TEXT;
    }
    if (deps.now() - changedAt >= LONG_TIMEOUT_MS) {
      return finish(stalled('The update is taking longer than expected.', version));
    }
    await deps.sleep(UPDATE_POLL_INTERVAL_MS, signal);
  }
}

/** Read the helper on page load, and resume an update that has not reported its result yet. */
export async function loadUpdaterAction(
  ui: ApplyUiState,
  signal: AbortSignal,
  deps: ApplyDeps = defaultApplyDeps
): Promise<void> {
  const res = await deps.status();
  if (signal.aborted) return;
  ui.loadError = res.ok ? '' : formatActionError(res);
  if (res.ok) ui.helper = res.data;
  const saved = deps.store.load();
  const status = res.ok ? res.data.status : null;
  const active = res.ok && (res.data.requested || status?.state === 'running');
  if (!saved && !active) return;
  // A finished status belongs to an earlier run, and so does its version.
  const version = status?.state === 'running' ? status.to : null;
  const run = saved ?? { version, baseline: status };
  deps.store.save(run);
  await watchUpdate(ui, run, signal, deps);
}

function refuse(ui: ApplyUiState, message: string): null {
  ui.errorMsg = message;
  ui.exclusive = false;
  ui.progress = '';
  return null;
}

/** Ask for the update. When the server accepts it, pass the returned run to `watchUpdate`. */
export async function startUpdateAction(
  ui: ApplyUiState,
  password: string,
  version: string,
  deps: ApplyDeps = defaultApplyDeps
): Promise<UpdateRun | null> {
  ui.errorMsg = '';
  if (!password) {
    ui.errorMsg = 'Enter the dashboard password to update.';
    return null;
  }
  ui.exclusive = true;
  ui.outcome = null;
  ui.progress = WAITING_TEXT;
  // Read before the request, so that an earlier result is never taken for this one.
  const before = await deps.status();
  if (!before.ok) return refuse(ui, formatActionError(before));
  const result = await deps.request(password);
  if (!result.ok) {
    const wrongPassword = result.status === 401;
    return refuse(ui, wrongPassword ? 'The password is incorrect.' : formatActionError(result));
  }
  const run = { version, baseline: before.data.status };
  deps.store.save(run);
  return run;
}
