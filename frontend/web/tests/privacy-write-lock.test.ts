import assert from 'node:assert/strict';
import { it as test } from 'node:test';
import { createActionState, runApiAction } from '../src/features/dashboard/logic/action-runner.ts';
import {
  PRIVACY_WRITE_KEYS,
  isPrivacyWritePending,
  shouldResetDraftAfterSave,
  waitForPrivacyWriteIdle
} from '../src/features/settings/logic/privacy-write-lock.ts';

test('no privacy write is pending on a fresh state', () => {
  assert.equal(isPrivacyWritePending(createActionState()), false);
});

test('each privacyFirewall write key locks the others', () => {
  for (const key of PRIVACY_WRITE_KEYS) {
    const state = createActionState();
    state.pending.push(key);
    assert.equal(isPrivacyWritePending(state), true, key);
  }
});

test('unrelated keys do not lock privacy writes', () => {
  const state = createActionState();
  state.pending.push('save:retention', 'conn:12', 'nerx');
  state.exclusive = true;
  assert.equal(isPrivacyWritePending(state), false);
});

test('the lock holds during a pending write and clears after, even on failure', async () => {
  const state = createActionState();
  let release: () => void = () => {};
  const gate = new Promise<void>((resolve) => (release = resolve));
  const running = runApiAction(state, 'ner', async () => {
    await gate;
    return { ok: false as const, status: 500, error: 'boom' };
  }, { successNotice: 'ok' });
  assert.equal(isPrivacyWritePending(state), true);
  release();
  await running;
  assert.equal(isPrivacyWritePending(state), false);
});

test('the lock stays while onSuccess reloads settings', async () => {
  const state = createActionState();
  let during = false;
  await runApiAction(state, 'rule:shortcut', async () => ({ ok: true as const, status: 200, data: 1 }), {
    successNotice: 'ok',
    onSuccess: async () => {
      during = isPrivacyWritePending(state);
    }
  });
  assert.equal(during, true);
  assert.equal(isPrivacyWritePending(state), false);
});

test('only a failed save resets the draft', () => {
  assert.equal(shouldResetDraftAfterSave('failed'), true);
  assert.equal(shouldResetDraftAfterSave('blocked'), false);
  assert.equal(shouldResetDraftAfterSave('saved'), false);
});

test('waitForPrivacyWriteIdle returns at once when free', async () => {
  assert.equal(await waitForPrivacyWriteIdle(() => false, { intervalMs: 1 }), true);
});

test('waitForPrivacyWriteIdle waits until the lock clears', async () => {
  let locked = true;
  setTimeout(() => (locked = false), 20);
  assert.equal(await waitForPrivacyWriteIdle(() => locked, { intervalMs: 2, timeoutMs: 1000 }), true);
  assert.equal(locked, false);
});

test('waitForPrivacyWriteIdle gives up after the timeout', async () => {
  assert.equal(await waitForPrivacyWriteIdle(() => true, { intervalMs: 2, timeoutMs: 30 }), false);
});
