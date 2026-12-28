import { isPending, type ActionState } from '../../dashboard/logic/action-runner.ts';

/**
 * Resource keys of every action that PATCHes the whole `privacyFirewall` object. The server
 * replaces it as one value, so two overlapping writes would lose one update.
 * `ner` is the NER section, `rule:shortcut` is the findings shortcut.
 */
export const PRIVACY_WRITE_KEYS = ['save:privacy', 'mode:privacy', 'ner', 'rule:shortcut'] as const;

export type PrivacyWriteKey = (typeof PRIVACY_WRITE_KEYS)[number];

/**
 * True while any privacyFirewall write is pending. Read it from the page-level action state,
 * which stays mounted while the NER section unmounts during a settings reload.
 */
export function isPrivacyWritePending(state: ActionState): boolean {
  return PRIVACY_WRITE_KEYS.some((key) => isPending(state, key));
}

/** Outcome of a privacyFirewall write. `blocked` means it never started because another write was pending. */
export type PrivacyWriteResult = 'saved' | 'failed' | 'blocked';

export const PRIVACY_WRITE_BLOCKED_NOTICE =
  'Another privacy save is still running. Wait for it to finish, then try again.';

/** Only a real failure resets the draft. A blocked save never started, so the draft stays. */
export function shouldResetDraftAfterSave(result: PrivacyWriteResult): boolean {
  return result === 'failed';
}

export interface WaitForIdleOptions {
  timeoutMs?: number;
  intervalMs?: number;
}

/**
 * Wait until `isLocked()` turns false. Resolves true when it is free, false after `timeoutMs`.
 * Pass a getter that reads page-level state: component props go stale when the component unmounts.
 */
export async function waitForPrivacyWriteIdle(
  isLocked: () => boolean,
  options: WaitForIdleOptions = {}
): Promise<boolean> {
  const timeoutMs = options.timeoutMs ?? 15000;
  const intervalMs = options.intervalMs ?? 50;
  const deadline = Date.now() + timeoutMs;
  while (isLocked()) {
    if (Date.now() >= deadline) return false;
    await new Promise((resolve) => setTimeout(resolve, intervalMs));
  }
  return true;
}
