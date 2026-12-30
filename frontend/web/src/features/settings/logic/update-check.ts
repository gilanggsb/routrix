import { formatActionError } from '../../dashboard/logic/action-runner.ts';
import {
  checkForUpdate,
  fetchBuildInfo,
  type BuildInfo,
  type UpdateCheck
} from '../services/settings-api.ts';

export interface UpdateUiState {
  build: BuildInfo | null;
  buildError: string;
  checking: boolean;
  result: UpdateCheck | null;
  errorMsg: string;
}

export function createUpdateUiState(): UpdateUiState {
  return { build: null, buildError: '', checking: false, result: null, errorMsg: '' };
}

export interface UpdateDeps {
  version: typeof fetchBuildInfo;
  check: typeof checkForUpdate;
}

export const defaultUpdateDeps: UpdateDeps = { version: fetchBuildInfo, check: checkForUpdate };

export function currentVersionLabel(build: BuildInfo | null): string {
  if (!build) return 'unknown';
  if (build.version) return build.version;
  if (!build.commit) return 'local build';
  const dirty = build.commit.endsWith('-dirty') ? '-dirty' : '';
  return `local build (${build.commit.slice(0, 7)}${dirty})`;
}

export function updateStatusText(result: UpdateCheck): string {
  if (result.updateAvailable) return `Version ${result.latest} is available.`;
  if (result.current === null) {
    return `The latest release is ${result.latest}. A local build is not compared with it.`;
  }
  return `No newer release. The latest release is ${result.latest}.`;
}

/** The command for the deploy bundle's Makefile, which takes the version without a "v". */
export function updateCommand(latest: string): string {
  return `make update VERSION=${latest}`;
}

/** Local information only: this never contacts GitHub. */
export async function loadBuildInfoAction(
  ui: UpdateUiState,
  deps: UpdateDeps = defaultUpdateDeps
): Promise<void> {
  const res = await deps.version();
  if (res.ok) ui.build = res.data;
  ui.buildError = res.ok ? '' : formatActionError(res);
}

export async function checkUpdateAction(
  ui: UpdateUiState,
  deps: UpdateDeps = defaultUpdateDeps
): Promise<void> {
  if (ui.checking) return;
  ui.checking = true;
  ui.errorMsg = '';
  ui.result = null;
  try {
    const res = await deps.check();
    if (res.ok) ui.result = res.data;
    else ui.errorMsg = formatActionError(res);
  } finally {
    ui.checking = false;
  }
}
