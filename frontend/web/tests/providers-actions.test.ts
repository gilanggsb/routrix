import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import { createActionState } from '../src/features/dashboard/logic/action-runner.ts';
import type { ProviderConnection } from '../src/lib/api-client.ts';
import { API_ROUTES } from '../src/lib/routes.ts';
import {
  deleteConnectionAction,
  deleteNodeAction,
  deleteSelectedConnectionsAction,
  importProviderModelsAction,
  isConnectionLocked,
  isProviderBusy,
  isProviderLocked,
  reorderConnectionsAction,
  saveConnectionAction,
  saveNodeAction,
  testAllConnectionsAction,
  testConnectionAction,
  testNodeAction,
  testProviderModelAction,
  toggleConnectionActiveAction,
  toggleProviderActiveAction
} from '../src/features/providers/logic/providers.ts';

function connection(id: string, priority: number): ProviderConnection {
  return {
    id,
    provider: 'openai',
    authType: 'apikey',
    name: id,
    priority,
    isActive: true,
    data: { baseUrl: 'https://api.example.test/v1' }
  } as unknown as ProviderConnection;
}

const json = (body: unknown) =>
  new Response(JSON.stringify(body), { status: 200, headers: { 'content-type': 'application/json' } });

/** Stub fetch so every request sees the keys that are pending at that moment. */
async function pendingDuringRequest(
  run: (ui: ReturnType<typeof createActionState>) => Promise<unknown>,
  body: unknown = { valid: true, status: 200 }
): Promise<string[]> {
  const ui = createActionState();
  const seen = new Set<string>();
  const original = globalThis.fetch;
  globalThis.fetch = (async (input: RequestInfo | URL) => {
    const url = String(input);
    if (url === API_ROUTES.auth.csrf) return json({ csrfToken: 'csrf' });
    if (url === API_ROUTES.auth.session || url === API_ROUTES.auth.refresh) return json({});
    for (const key of ui.pending) seen.add(key);
    return new Response(JSON.stringify(body), {
      status: 200,
      headers: { 'content-type': 'application/json' }
    });
  }) as typeof fetch;
  try {
    await run(ui);
  } finally {
    globalThis.fetch = original;
  }
  assert.deepEqual(ui.pending, []);
  assert.equal(ui.exclusive, false);
  return [...seen];
}

const done = async () => {};
const saved = { connection: { id: 'c1', name: 'One' }, node: { id: 'n1', name: 'Node' } };

describe('provider action keys', () => {
  it('keeps connection actions under conn:<id>', async () => {
    const one = connection('c1', 1);
    assert.deepEqual(await pendingDuringRequest((ui) => testConnectionAction(ui, 'c1')), ['conn:c1']);
    assert.deepEqual(await pendingDuringRequest((ui) => deleteConnectionAction(ui, 'c1', done)), ['conn:c1']);
    assert.deepEqual(
      await pendingDuringRequest((ui) => toggleConnectionActiveAction(ui, one, false, done), saved),
      ['conn:c1']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => saveConnectionAction(ui, 'c1', {} as never, done), saved),
      ['conn:c1']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => saveConnectionAction(ui, null, {} as never, done), saved),
      ['conn:new']
    );
  });

  it('keeps provider-wide actions under provider:<id>:<action>', async () => {
    const list = [connection('c1', 1), connection('c2', 2)];
    assert.deepEqual(
      await pendingDuringRequest((ui) => toggleProviderActiveAction(ui, 'openai', list, false, done), saved),
      ['provider:openai:toggle']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => deleteSelectedConnectionsAction(ui, 'openai', ['c1'], done)),
      ['provider:openai:bulk-delete']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => reorderConnectionsAction(ui, 'openai', list, 'c2', 'up', done), saved),
      ['provider:openai:reorder']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => testAllConnectionsAction(ui, 'openai', list)),
      ['provider:openai:test-all']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => importProviderModelsAction(ui, 'openai', 'c1', 'oa', [], done), {
        data: []
      }),
      ['provider:openai:import']
    );
  });

  it('keeps node actions under the node provider', async () => {
    assert.deepEqual(await pendingDuringRequest((ui) => testNodeAction(ui, 'n1')), ['provider:n1:test-node']);
    assert.deepEqual(
      await pendingDuringRequest((ui) => deleteNodeAction(ui, 'n1', done), { deleted: true }),
      ['provider:n1:delete-node']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => saveNodeAction(ui, 'n1', {} as never, done), saved),
      ['provider:n1:save-node']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => saveNodeAction(ui, null, {} as never, done), saved),
      ['node:new']
    );
  });

  it('tests each model under its own key and reports the outcome', async () => {
    let outcome = '';
    const keys = await pendingDuringRequest(async (ui) => {
      outcome = await testProviderModelAction(ui, 'oa/gpt-4o');
    }, {});
    assert.deepEqual(keys, ['test:model:oa/gpt-4o']);
    assert.equal(outcome, 'ok');
  });

  it('clears the key and reports an error when a probe says the target is invalid', async () => {
    const ui = createActionState();
    const original = globalThis.fetch;
    globalThis.fetch = (async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === API_ROUTES.auth.csrf) return json({ csrfToken: 'csrf' });
      if (url === API_ROUTES.auth.session || url === API_ROUTES.auth.refresh) return json({});
      return json({ valid: false, status: 503 });
    }) as typeof fetch;
    try {
      await testConnectionAction(ui, 'c1', 'One');
    } finally {
      globalThis.fetch = original;
    }
    assert.deepEqual(ui.pending, []);
    assert.equal(ui.notice, '');
    assert.ok(/check failed.*503/.test(ui.errorMsg));
  });
});

describe('provider lock helpers', () => {
  it('locks a row for its own key or its provider, not for a sibling', () => {
    const ui = createActionState();
    ui.pending.push('conn:c1');
    assert.equal(isConnectionLocked(ui, 'openai', 'c1'), true);
    assert.equal(isConnectionLocked(ui, 'openai', 'c2'), false);
    ui.pending.push('provider:openai:reorder');
    assert.equal(isConnectionLocked(ui, 'openai', 'c2'), true);
    assert.equal(isConnectionLocked(ui, 'claude', 'c9'), false);
  });

  it('holds back provider-wide actions while one connection is busy', () => {
    const ui = createActionState();
    const list = [{ id: 'c1' }, { id: 'c2' }];
    assert.equal(isProviderBusy(ui, 'openai', list), false);
    ui.pending.push('conn:c2');
    assert.equal(isProviderBusy(ui, 'openai', list), true);
    assert.equal(isProviderLocked(ui, 'openai'), false);
    assert.equal(isProviderBusy(ui, 'openai', [{ id: 'c3' }]), false);
  });

  it('does not match another provider by prefix', () => {
    const ui = createActionState();
    ui.pending.push('provider:openai-compatible:toggle');
    assert.equal(isProviderLocked(ui, 'openai'), false);
  });
});
