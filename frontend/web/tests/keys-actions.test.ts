import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import { createActionState } from '../src/features/dashboard/logic/action-runner.ts';
import type { ApiKeyMeta } from '../src/lib/api-client.ts';
import { API_ROUTES } from '../src/lib/routes.ts';
import {
  createGeneratedKeyAction,
  deleteKeyAction,
  isKeyLocked,
  keyActionKey,
  updateKeyLimitsAction,
  updateKeyMetadataAction
} from '../src/features/keys/logic/keys.ts';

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
  assert.equal(ui.exclusive, false);
  return [...seen];
}

const done = async () => {};

const key = {
  id: 'k1',
  name: 'One',
  isActive: true,
  accessRestricted: false,
  accessAllow: null
} as unknown as ApiKeyMeta;
const saved = { apiKey: key };

describe('key action keys', () => {
  it('keeps every key action under key:<id>', async () => {
    const seen = [
      await pendingDuringRequest(
        (ui) => updateKeyMetadataAction(ui, key, { accessRestricted: true }, done, 'restrict'),
        saved
      ),
      await pendingDuringRequest(
        (ui) => updateKeyMetadataAction(ui, key, { accessAllow: 'a' }, done, 'allow'),
        saved
      ),
      await pendingDuringRequest(
        (ui) => updateKeyMetadataAction(ui, key, { isActive: false }, done, 'active'),
        saved
      ),
      await pendingDuringRequest((ui) => updateKeyLimitsAction(ui, key, {} as never, done), saved),
      await pendingDuringRequest((ui) => deleteKeyAction(ui, 'k1', done))
    ];
    assert.deepEqual(seen, [
      ['key:k1:restrict'],
      ['key:k1:allow'],
      ['key:k1:active'],
      ['key:k1:limits'],
      ['key:k1:delete']
    ]);
  });

  it('keeps the create modal under create:key', async () => {
    assert.deepEqual(
      await pendingDuringRequest((ui) => createGeneratedKeyAction(ui, 'New', async () => {}), saved),
      ['create:key']
    );
  });

  it('adds no key when the name is empty', async () => {
    assert.deepEqual(
      await pendingDuringRequest((ui) => createGeneratedKeyAction(ui, '  ', async () => {})),
      []
    );
  });
});

describe('key locks', () => {
  it('locks one key and leaves the others usable', () => {
    const ui = createActionState();
    ui.pending.push(keyActionKey('k1', 'delete'));
    assert.equal(isKeyLocked(ui, 'k1'), true);
    assert.equal(isKeyLocked(ui, 'k2'), false);
  });

  it('a create save locks no key row', () => {
    const ui = createActionState();
    ui.pending.push('create:key');
    assert.equal(isKeyLocked(ui, 'k1'), false);
  });

  it('does not match a key id that only shares a prefix', () => {
    const ui = createActionState();
    ui.pending.push(keyActionKey('k10', 'limits'));
    assert.equal(isKeyLocked(ui, 'k1'), false);
  });
});
