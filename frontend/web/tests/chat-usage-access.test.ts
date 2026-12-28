import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  createChatUsageAccessModel,
  loadChatUsageAccessSetting,
  saveChatUsageAccessSetting
} from '../src/features/usage/logic/chat-usage-access.ts';

/** In-memory /api/settings; `failing` methods answer 500. */
function stubSettings(failing: string[] = []) {
  const stored = { chatUsageAccess: false };
  const patches: unknown[] = [];
  globalThis.fetch = (async (input: string | URL | Request, init?: RequestInit) => {
    const url = String(input);
    const method = init?.method ?? 'GET';
    const json = (body: unknown, status = 200) =>
      new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
    if (url.includes('/auth/csrf')) return json({ csrfToken: 'test' });
    if (url.includes('require-login')) return json({ requireLogin: true });
    if (failing.includes(method)) return json({ error: 'boom' }, 500);
    if (method === 'PATCH') {
      const patch = JSON.parse(String(init?.body));
      patches.push(patch);
      Object.assign(stored, patch);
    }
    return json(stored);
  }) as typeof fetch;
  return { stored, patches };
}

describe('usage page chat usage access', () => {
  it('loads the saved flag', async () => {
    const api = stubSettings();
    api.stored.chatUsageAccess = true;
    const model = createChatUsageAccessModel();
    await loadChatUsageAccessSetting(model);
    assert.deepEqual([model.enabled, model.loading, model.loadError], [true, false, '']);
  });

  it('saves the flag and reloads it', async () => {
    const api = stubSettings();
    const model = createChatUsageAccessModel();
    assert.equal(await saveChatUsageAccessSetting(model, true), true);
    assert.deepEqual(api.patches, [{ chatUsageAccess: true }]);
    assert.equal(model.enabled, true);
    assert.equal(model.ui.pending.length, 0);
    assert.ok(model.ui.notice);
  });

  it('reports a failed load', async () => {
    stubSettings(['GET']);
    const model = createChatUsageAccessModel();
    await loadChatUsageAccessSetting(model);
    assert.equal(model.enabled, false);
    assert.equal(model.loading, false);
    assert.ok(model.loadError);
  });

  it('keeps the saved value when save fails', async () => {
    stubSettings(['PATCH']);
    const model = createChatUsageAccessModel();
    assert.equal(await saveChatUsageAccessSetting(model, true), false);
    assert.equal(model.enabled, false);
    assert.ok(model.ui.errorMsg);
  });
});
