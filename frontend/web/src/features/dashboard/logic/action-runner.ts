import type { ApiCallResult } from '../../../lib/api-client';

export interface ActionState {
  busy: boolean;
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
  return { busy: false, errorMsg: '', notice: '' };
}

/** Execute an API mutation with shared busy, errorMsg, and notice lifecycle handling. */
export async function runApiAction<T>(
  state: ActionState,
  run: () => Promise<ApiCallResult<T>>,
  options: {
    successNotice: string | ((data: T) => string);
    onSuccess?: (data: T) => void | Promise<void>;
    formatError?: (result: { status: number; error: string }) => string;
  }
): Promise<MutationResult<T>> {
  state.busy = true;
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
    state.busy = false;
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
  }
): Promise<boolean> {
  if (ids.length === 0) return false;
  state.busy = true;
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
    state.busy = false;
  }
}
