import type { ApiCallResult } from '../../../lib/api-client';

export interface ActionState {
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

/** Format an API failure result for display inside feature banners. */
export function formatActionError(result: { status: number; error: string }): string {
  if (result.status === 400) {
    return `Request rejected (400): ${result.error}`;
  }
  return result.error;
}

/** Create a clean default reactive action state object for Svelte components. */
export function createActionState(): ActionState {
  return { pending: [], exclusive: false, errorMsg: '', notice: '' };
}

function addPending(state: ActionState, key: string): void {
  state.pending.push(key);
}

function removePending(state: ActionState, key: string): void {
  const index = state.pending.indexOf(key);
  if (index >= 0) state.pending.splice(index, 1);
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
  try {
    return await run();
  } finally {
    state.exclusive = false;
  }
}

interface ApiActionOptions<T> {
  successNotice: string | ((data: T) => string);
  onSuccess?: (data: T) => void | Promise<void>;
  formatError?: (result: { status: number; error: string }) => string;
}

/**
 * Execute an API mutation with shared errorMsg and notice handling.
 * The `key` is tracked in `state.pending` until the action settles.
 */
export async function runApiAction<T>(
  state: ActionState,
  key: string,
  run: () => Promise<ApiCallResult<T>>,
  options: ApiActionOptions<T>
): Promise<MutationResult<T>> {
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

/** Execute a batch of identical API mutations concurrently with shared pending key, errorMsg, and notice handling. */
export async function runBatchMutation(
  state: ActionState,
  ids: ReadonlyArray<string>,
  runItem: (id: string) => Promise<ApiCallResult<unknown>>,
  options: {
    successNotice: (count: number) => string;
    onDone: () => Promise<void>;
    key: string;
  }
): Promise<boolean> {
  if (ids.length === 0) return false;
  const { key } = options;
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
