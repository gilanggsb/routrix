import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import { createActionState } from '../src/features/dashboard/logic/action-runner.ts';
import { API_ROUTES } from '../src/lib/routes.ts';
import {
  CLEAR_LOG_KEY,
  clearConsoleLogAction,
  isClearingLog
} from '../src/features/console-log/logic/console-log-actions.ts';

const json = (body: unknown) =>
  new Response(JSON.stringify(body), { status: 200, headers: { 'content-type': 'application/json' } });

describe('console log clear action', () => {
  it('holds clear:log while the request runs, then runs onCleared', async () => {
    const ui = createActionState();
    const seen: boolean[] = [];
    const original = globalThis.fetch;
    globalThis.fetch = (async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === API_ROUTES.auth.csrf) return json({ csrfToken: 'csrf' });
      if (url === API_ROUTES.auth.session || url === API_ROUTES.auth.refresh) return json({});
      seen.push(isClearingLog(ui), ui.pending[0] === CLEAR_LOG_KEY);
      return json({});
    }) as typeof fetch;
    let cleared = false;
    try {
      const result = await clearConsoleLogAction(ui, () => {
        cleared = true;
      });
      assert.equal(result.ok, true);
    } finally {
      globalThis.fetch = original;
    }
    assert.deepEqual(seen, [true, true]);
    assert.equal(cleared, true);
    assert.equal(ui.notice, 'Console log cleared.');
    assert.deepEqual(ui.pending, []);
    assert.equal(isClearingLog(ui), false);
  });

  it('ignores other pending keys', () => {
    const ui = createActionState();
    ui.pending.push('save:other');
    assert.equal(isClearingLog(ui), false);
  });
});
