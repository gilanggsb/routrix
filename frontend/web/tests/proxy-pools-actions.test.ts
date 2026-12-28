import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import { createActionState } from '../src/features/dashboard/logic/action-runner.ts';
import { API_ROUTES } from '../src/lib/routes.ts';
import {
  deleteProxyPoolAction,
  isProxyPoolRowLocked,
  isProxyPoolSaving,
  saveProxyPoolAction,
  testProxyPoolAction
} from '../src/features/proxy-pools/logic/proxy-pools.ts';

const json = (body: unknown) =>
  new Response(JSON.stringify(body), { status: 200, headers: { 'content-type': 'application/json' } });

/** Stub fetch so every request sees the keys that are pending at that moment. */
async function pendingDuringRequest(
  run: (ui: ReturnType<typeof createActionState>) => Promise<unknown>,
  body: unknown = {}
): Promise<string[]> {
  const ui = createActionState();
  const seen = new Set<string>();
  const original = globalThis.fetch;
  globalThis.fetch = (async (input: RequestInfo | URL) => {
    const url = String(input);
    if (url === API_ROUTES.auth.csrf) return json({ csrfToken: 'csrf' });
    if (url === API_ROUTES.auth.session || url === API_ROUTES.auth.refresh) return json({});
    for (const key of ui.pending) seen.add(key);
    return json(body);
  }) as typeof fetch;
  try {
    await run(ui);
  } finally {
    globalThis.fetch = original;
  }
  assert.deepEqual(ui.pending, []);
  return [...seen];
}

const done = async () => {};
const payload = { id: 'p1', isActive: true, testStatus: null, data: {} };

describe('proxy pool action keys', () => {
  it('saves under save:pool', async () => {
    const saved = { proxyPool: { id: 'p1' } };
    assert.deepEqual(
      await pendingDuringRequest((ui) => saveProxyPoolAction(ui, null, payload, done), saved),
      ['save:pool']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => saveProxyPoolAction(ui, 'p1', payload, done), saved),
      ['save:pool']
    );
  });

  it('keeps test and delete under the pool row key', async () => {
    assert.deepEqual(
      await pendingDuringRequest((ui) => testProxyPoolAction(ui, 'p1', done), { valid: true }),
      ['pool:p1:test']
    );
    assert.deepEqual(await pendingDuringRequest((ui) => deleteProxyPoolAction(ui, 'p1', done)), [
      'pool:p1:delete'
    ]);
  });
});

describe('proxy pool locks', () => {
  it('locks only the row that runs an action', () => {
    const ui = createActionState();
    ui.pending.push('pool:p1:test');
    assert.equal(isProxyPoolRowLocked(ui, 'p1'), true);
    assert.equal(isProxyPoolRowLocked(ui, 'p2'), false);
    assert.equal(isProxyPoolRowLocked(ui, 'p'), false);
    assert.equal(isProxyPoolSaving(ui), false);
  });

  it('keeps rows usable while the form saves', () => {
    const ui = createActionState();
    ui.pending.push('save:pool');
    assert.equal(isProxyPoolSaving(ui), true);
    assert.equal(isProxyPoolRowLocked(ui, 'p1'), false);
  });
});
