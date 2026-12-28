import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import { createActionState } from '../src/features/dashboard/logic/action-runner.ts';
import type { ComboItem } from '../src/lib/api-client.ts';
import { API_ROUTES } from '../src/lib/routes.ts';
import {
  BULK_ALIASES_KEY,
  BULK_COMBOS_KEY,
  deleteAliasAction,
  deleteComboAction,
  deleteSelectedAliasesAction,
  deleteSelectedCombosAction,
  isAliasListLocked,
  isAliasRowLocked,
  isComboListLocked,
  isComboRowLocked,
  saveAliasAction,
  saveComboAction,
  updateComboStrategyAction
} from '../src/features/models/logic/models.ts';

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

const combo = { id: 'c1', name: 'Main', kind: 'fallback', models: [] } as unknown as ComboItem;
const payload = { id: 'c1', name: 'Main', kind: 'fallback', models: [] };

describe('models action keys', () => {
  it('keeps alias actions under alias:<id> and create:alias', async () => {
    assert.deepEqual(
      await pendingDuringRequest((ui) => saveAliasAction(ui, null, 'a', 'm', done), { alias: 'a', model: 'm' }),
      ['create:alias']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => saveAliasAction(ui, 'a', 'a', 'm', done), { alias: 'a', model: 'm' }),
      ['alias:a']
    );
    assert.deepEqual(await pendingDuringRequest((ui) => deleteAliasAction(ui, 'a', done)), ['alias:a:delete']);
    assert.deepEqual(
      await pendingDuringRequest((ui) => deleteSelectedAliasesAction(ui, ['a', 'b'], done)),
      ['bulk:aliases']
    );
  });

  it('keeps combo actions under combo:<id> and create:combo', async () => {
    const saved = { combo };
    assert.deepEqual(
      await pendingDuringRequest((ui) => saveComboAction(ui, null, payload, done), saved),
      ['create:combo']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => saveComboAction(ui, 'c1', payload, done), saved),
      ['combo:c1']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => updateComboStrategyAction(ui, combo, 'round-robin', done), saved),
      ['combo:c1']
    );
    assert.deepEqual(await pendingDuringRequest((ui) => deleteComboAction(ui, 'c1', done)), ['combo:c1:delete']);
    assert.deepEqual(
      await pendingDuringRequest((ui) => deleteSelectedCombosAction(ui, ['c1', 'c2'], done)),
      ['bulk:combos']
    );
  });

  it('clears the key when a request fails', async () => {
    const ui = createActionState();
    const original = globalThis.fetch;
    globalThis.fetch = (async () => {
      throw new Error('network down');
    }) as typeof fetch;
    try {
      await deleteAliasAction(ui, 'a', done).catch(() => undefined);
    } finally {
      globalThis.fetch = original;
    }
    assert.deepEqual(ui.pending, []);
  });
});

describe('models locks', () => {
  it('locks one alias row only', () => {
    const ui = createActionState();
    ui.pending.push('alias:a:delete');
    assert.equal(isAliasRowLocked(ui, 'a'), true);
    assert.equal(isAliasRowLocked(ui, 'b'), false);
    assert.equal(isAliasListLocked(ui), true);
    assert.equal(isComboListLocked(ui), false);
  });

  it('locks one combo row only', () => {
    const ui = createActionState();
    ui.pending.push('combo:c1');
    assert.equal(isComboRowLocked(ui, 'c1'), true);
    assert.equal(isComboRowLocked(ui, 'c2'), false);
    assert.equal(isAliasListLocked(ui), false);
  });

  it('bulk alias delete locks alias rows and never combos', () => {
    const ui = createActionState();
    ui.pending.push(BULK_ALIASES_KEY);
    assert.equal(isAliasRowLocked(ui, 'a'), true);
    assert.equal(isAliasListLocked(ui), true);
    assert.equal(isComboRowLocked(ui, 'c1'), false);
    assert.equal(isComboListLocked(ui), false);
  });

  it('bulk combo delete locks combo rows and never aliases', () => {
    const ui = createActionState();
    ui.pending.push(BULK_COMBOS_KEY);
    assert.equal(isComboRowLocked(ui, 'c1'), true);
    assert.equal(isComboListLocked(ui), true);
    assert.equal(isAliasRowLocked(ui, 'a'), false);
    assert.equal(isAliasListLocked(ui), false);
  });

  it('a create save locks no row', () => {
    const ui = createActionState();
    ui.pending.push('create:alias', 'create:combo');
    assert.equal(isAliasRowLocked(ui, 'a'), false);
    assert.equal(isComboRowLocked(ui, 'c1'), false);
    assert.equal(isAliasListLocked(ui), false);
    assert.equal(isComboListLocked(ui), false);
  });
});
