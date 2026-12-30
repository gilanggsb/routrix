import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import { createActionState, isPending } from '../src/features/dashboard/logic/action-runner.ts';
import {
  saveSettingsFormAction,
  savePricingSyncAction,
  triggerPricingSyncAction,
  DEFAULT_PRICING_SYNC_VALUES
} from '../src/features/settings/logic/settings.ts';
import { DEFAULT_SETTINGS_FORM_VALUES } from '../src/features/settings/logic/settings-pure.ts';

/** Stub fetch so every request sees the keys that are pending at that moment. */
function stubFetch(onRequest: () => void): () => void {
  const original = globalThis.fetch;
  globalThis.fetch = (async () => {
    onRequest();
    return new Response(JSON.stringify({ modelCount: 0 }), {
      status: 200,
      headers: { 'content-type': 'application/json' }
    });
  }) as typeof fetch;
  return () => {
    globalThis.fetch = original;
  };
}

async function pendingDuringRequest(run: (ui: ReturnType<typeof createActionState>) => Promise<unknown>) {
  const ui = createActionState();
  let seen: string[] = [];
  const restore = stubFetch(() => {
    seen = [...ui.pending];
  });
  try {
    await run(ui);
  } finally {
    restore();
  }
  assert.deepEqual(ui.pending, []);
  assert.equal(ui.exclusive, false);
  return seen;
}

describe('settings action keys', () => {
  it('uses save:config for the form and save:json for advanced JSON', async () => {
    const form = await pendingDuringRequest((ui) =>
      saveSettingsFormAction(ui, { ...DEFAULT_SETTINGS_FORM_VALUES }, async () => {})
    );
    assert.deepEqual(form, ['save:config']);
    const json = await pendingDuringRequest((ui) =>
      saveSettingsFormAction(ui, { ...DEFAULT_SETTINGS_FORM_VALUES }, async () => {}, '{}')
    );
    assert.deepEqual(json, ['save:json']);
  });

  it('keeps pricing save, reset, and sync under their own keys', async () => {
    const save = await pendingDuringRequest((ui) =>
      savePricingSyncAction(ui, DEFAULT_PRICING_SYNC_VALUES, async () => {})
    );
    assert.deepEqual(save, ['save:pricing-sync']);
    const reset = await pendingDuringRequest((ui) =>
      savePricingSyncAction(ui, DEFAULT_PRICING_SYNC_VALUES, async () => {}, 'done', 'reset:pricing')
    );
    assert.deepEqual(reset, ['reset:pricing']);
    const sync = await pendingDuringRequest((ui) => triggerPricingSyncAction(ui, async () => {}));
    assert.deepEqual(sync, ['sync:pricing']);
  });

  it('does not match another settings key by prefix', async () => {
    const ui = createActionState();
    ui.pending.push('save:config');
    assert.equal(isPending(ui, 'save:json'), false);
  });
});
