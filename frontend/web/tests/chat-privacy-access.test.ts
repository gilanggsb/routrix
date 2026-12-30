import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { buildSettingsPatch } from '../src/features/settings/logic/settings-pure.ts';
import {
  createChatPrivacyAccessModel,
  loadChatPrivacyAccessSetting,
  saveChatPrivacyAccessSetting
} from '../src/features/privacy/logic/chat-privacy-access.ts';

/** In-memory /api/settings; `failing` methods answer 500. */
function stubSettings(failing: string[] = []) {
  const stored = { chatPrivacyAccess: false };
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

describe('privacy page chat privacy access', () => {
  it('loads the saved flag', async () => {
    const api = stubSettings();
    api.stored.chatPrivacyAccess = true;
    const model = createChatPrivacyAccessModel();
    await loadChatPrivacyAccessSetting(model);
    assert.deepEqual([model.enabled, model.loading, model.loadError], [true, false, '']);
  });

  it('saves the flag and reloads it', async () => {
    const api = stubSettings();
    const model = createChatPrivacyAccessModel();
    assert.equal(await saveChatPrivacyAccessSetting(model, true), true);
    assert.deepEqual(api.patches, [{ chatPrivacyAccess: true }]);
    assert.equal(model.enabled, true);
    assert.equal(model.ui.pending.length, 0);
    assert.ok(model.ui.notice);
  });

  it('reports a failed load', async () => {
    stubSettings(['GET']);
    const model = createChatPrivacyAccessModel();
    await loadChatPrivacyAccessSetting(model);
    assert.equal(model.enabled, false);
    assert.equal(model.loading, false);
    assert.ok(model.loadError);
  });

  it('keeps the saved value when save fails', async () => {
    stubSettings(['PATCH']);
    const model = createChatPrivacyAccessModel();
    assert.equal(await saveChatPrivacyAccessSetting(model, true), false);
    assert.equal(model.enabled, false);
    assert.ok(model.ui.errorMsg);
  });

  it('is not reset by the advanced JSON of the Settings page', () => {
    const patch = buildSettingsPatch(
      {
        fallbackStrategy: 'fallback',
        upstreamHandshakeTimeoutSecs: 60,
        upstreamIdleTimeoutSecs: 120
      },
      '{"chatPrivacyAccess":false}'
    );
    assert.deepEqual(patch, {
      ok: true,
      value: {
        fallbackStrategy: 'fallback',
        upstreamHandshakeTimeoutSecs: 60,
        upstreamIdleTimeoutSecs: 120
      }
    });
  });
});
