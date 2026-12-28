import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import {
  createRestartUiState,
  restartServerAction,
  waitForServerBack,
  type RestartDeps
} from '../src/features/settings/logic/server-restart.ts';

function clock() {
  let t = 0;
  return {
    now: () => t,
    sleep: async (ms: number) => {
      t += ms;
    }
  };
}

function deps(over: Partial<RestartDeps> = {}): RestartDeps {
  return {
    restart: async () => ({ ok: true, status: 202, data: { restarting: true } }),
    ping: async () => true,
    ...clock(),
    ...over
  };
}

describe('restart server flow', () => {
  it('needs a password before it calls the server', async () => {
    const ui = createRestartUiState();
    let called = 0;
    const ok = await restartServerAction(ui, '', async () => {}, deps({
      restart: async () => {
        called += 1;
        return { ok: true, status: 202, data: {} };
      }
    }));
    assert.equal(ok, false);
    assert.equal(called, 0);
    assert.ok(/password/i.test(ui.errorMsg));
  });

  it('shows a wrong password message and does not poll', async () => {
    const ui = createRestartUiState();
    let pings = 0;
    const ok = await restartServerAction(ui, 'nope', async () => {}, deps({
      restart: async () => ({ ok: false, status: 401, error: 'dashboard auth denied' }),
      ping: async () => {
        pings += 1;
        return true;
      }
    }));
    assert.equal(ok, false);
    assert.equal(ui.errorMsg, 'The password is incorrect.');
    assert.equal(pings, 0);
    assert.equal(ui.exclusive, false);
    assert.equal(ui.exclusive, false);
    assert.equal(ui.restarting, false);
  });

  it('maps a pending restart and an unsupported build to clear messages', async () => {
    for (const [status, text] of [
      [409, /already in progress/],
      [501, /cannot restart itself/]
    ] as const) {
      const ui = createRestartUiState();
      await restartServerAction(ui, 'pw', async () => {}, deps({
        restart: async () => ({ ok: false, status, error: 'x' })
      }));
      assert.ok(text.test(ui.errorMsg));
    }
  });

  it('shows Restarting, waits for the server to come back, then reloads data', async () => {
    const ui = createRestartUiState();
    const answers = [true, false, false, true];
    const seen: boolean[] = [];
    let reloaded = 0;
    const ok = await restartServerAction(
      ui,
      'pw',
      async () => {
        reloaded += 1;
      },
      deps({
        ping: async () => {
          seen.push(ui.restarting);
          return answers.shift() ?? true;
        }
      })
    );
    assert.equal(ok, true);
    assert.deepEqual(seen, [true, true, true, true]);
    assert.equal(reloaded, 1);
    assert.equal(ui.notice, 'Server restarted.');
    assert.equal(ui.errorMsg, '');
    assert.equal(ui.restarting, false);
  });

  it('ignores an early answer from the old process until it was seen down', async () => {
    const c = clock();
    let calls = 0;
    const back = await waitForServerBack({
      ...c,
      ping: async () => {
        calls += 1;
        return calls !== 3; // up, up, down, up
      }
    });
    assert.equal(back, true);
    assert.equal(calls, 4);
  });

  it('holds the exclusive lock while it restarts and always clears it', async () => {
    const ui = createRestartUiState();
    const during: boolean[] = [];
    await restartServerAction(ui, 'pw', async () => {}, deps({
      ping: async () => {
        during.push(ui.exclusive);
        return true;
      }
    }));
    assert.deepEqual(during.every(Boolean), true);
    assert.equal(ui.exclusive, false);
    assert.equal(ui.exclusive, false);

    const failing = createRestartUiState();
    let caught = '';
    try {
      await restartServerAction(failing, 'pw', async () => {}, deps({
        restart: async () => {
          throw new Error('boom');
        }
      }));
    } catch (error) {
      caught = error instanceof Error ? error.message : '';
    }
    assert.equal(caught, 'boom');
    assert.equal(failing.exclusive, false);
    assert.equal(failing.exclusive, false);
  });

  it('gives up with an error after the timeout and does not reload', async () => {
    const ui = createRestartUiState();
    let reloaded = 0;
    const ok = await restartServerAction(
      ui,
      'pw',
      async () => {
        reloaded += 1;
      },
      deps({ ping: async () => false })
    );
    assert.equal(ok, false);
    assert.ok(/did not answer within 60 seconds/.test(ui.errorMsg));
    assert.equal(reloaded, 0);
    assert.equal(ui.exclusive, false);
  });
});
