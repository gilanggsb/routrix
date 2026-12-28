import type { ApiCallResult } from '../../../lib/api-client';

export interface ActionState {
  /** Derived: true while any keyed action is pending or an exclusive action runs. Legacy callers may still set it. */
  busy: boolean;
  /** Keys of in-flight actions. An array (not a Set) so Svelte `$state` tracks it. A key repeats if run twice at once. */
  pending: string[];
  /** True only for full-page locks (import database, server restart). */
  exclusive: boolean;
  errorMsg: string;
  notice: string;
}

export interface MutationResult<T = unknown> {
  ok: boolean;
  data?: T;
  errorMsg: string;
  notice: string;
}

const LEGACY_KEY = '__action';

/** Format an API failure result for display inside feature banners. */
export function formatActionError(result: { status: number; error: string }): string {
  if (result.status === 400) {
    return `Request rejected (400): ${result.error}`;
  }
  return result.error;
}

/** Create a clean default reactive action state object for Svelte components. */
export function createActionState(): ActionState {
  return { busy: false, pending: [], exclusive: false, errorMsg: '', notice: '' };
}

function syncBusy(state: ActionState): void {
  state.busy = state.pending.length > 0 || state.exclusive;
}

function addPending(state: ActionState, key: string): void {
  state.pending.push(key);
  syncBusy(state);
}

function removePending(state: ActionState, key: string): void {
  const index = state.pending.indexOf(key);
  if (index >= 0) state.pending.splice(index, 1);
  syncBusy(state);
}

/**
 * True when `keyOrPrefix` equals a pending key, or is a prefix at a ":" boundary.
 * `isPending(ui, 'conn')` matches `conn:12`; it does not match `connection`.
 */
export function isPending(state: ActionState, keyOrPrefix: string): boolean {
  const prefix = keyOrPrefix.endsWith(':') ? keyOrPrefix : `${keyOrPrefix}:`;
  return state.pending.some((key) => key === keyOrPrefix || key.startsWith(prefix));
}

/** Run a full-page locking action. The flag always clears, even when `run` throws. */
export async function runExclusive<T>(state: ActionState, run: () => Promise<T>): Promise<T> {
  state.exclusive = true;
  syncBusy(state);
  try {
    return await run();
  } finally {
    state.exclusive = false;
    syncBusy(state);
  }
}

interface ApiActionOptions<T> {
  successNotice: string | ((data: T) => string);
  onSuccess?: (data: T) => void | Promise<void>;
  formatError?: (result: { status: number; error: string }) => string;
}

/**
 * Execute an API mutation with shared errorMsg and notice handling.
 * Pass a `key` to track the action in `state.pending`; without one, a shared legacy key is used.
 */
export function runApiAction<T>(
  state: ActionState,
  key: string,
  run: () => Promise<ApiCallResult<T>>,
  options: ApiActionOptions<T>
): Promise<MutationResult<T>>;
export function runApiAction<T>(
  state: ActionState,
  run: () => Promise<ApiCallResult<T>>,
  options: ApiActionOptions<T>
): Promise<MutationResult<T>>;
export async function runApiAction<T>(
  state: ActionState,
  keyOrRun: string | (() => Promise<ApiCallResult<T>>),
  runOrOptions: (() => Promise<ApiCallResult<T>>) | ApiActionOptions<T>,
  maybeOptions?: ApiActionOptions<T>
): Promise<MutationResult<T>> {
  const key = typeof keyOrRun === 'string' ? keyOrRun : LEGACY_KEY;
  const run = (typeof keyOrRun === 'string' ? runOrOptions : keyOrRun) as () => Promise<
    ApiCallResult<T>
  >;
  const options = (typeof keyOrRun === 'string' ? maybeOptions : runOrOptions) as ApiActionOptions<T>;
  addPending(state, key);
  state.errorMsg = '';
  state.notice = '';
  try {
    const res = await run();
    if (!res.ok) {
      const errorMsg = (options.formatError ?? formatActionError)(res);
      state.errorMsg = errorMsg;
      return { ok: false, errorMsg, notice: '' };
    }
    const notice =
      typeof options.successNotice === 'function'
        ? options.successNotice(res.data)
        : options.successNotice;
    if (options.onSuccess) {
      await options.onSuccess(res.data);
    }
    state.notice = notice;
    return { ok: true, data: res.data, errorMsg: '', notice };
  } finally {
    removePending(state, key);
  }
}

/** Execute a batch of identical API mutations concurrently with shared busy, errorMsg, and notice handling. */
export async function runBatchMutation(
  state: ActionState,
  ids: ReadonlyArray<string>,
  runItem: (id: string) => Promise<ApiCallResult<unknown>>,
  options: {
    successNotice: (count: number) => string;
    onDone: () => Promise<void>;
    key?: string;
  }
): Promise<boolean> {
  if (ids.length === 0) return false;
  const key = options.key ?? LEGACY_KEY;
  addPending(state, key);
  state.errorMsg = '';
  state.notice = '';
  try {
    const results = await Promise.all(ids.map((id) => runItem(id)));
    const failed = results.find((res) => !res.ok);
    if (failed && !failed.ok) {
      state.errorMsg = failed.error;
      await options.onDone();
      return false;
    }
    state.notice = options.successNotice(ids.length);
    await options.onDone();
    return true;
  } finally {
    removePending(state, key);
  }
}
