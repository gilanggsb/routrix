import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import {
  createActionState,
  isPending,
  runApiAction,
  runBatchMutation,
  runExclusive
} from '../src/features/dashboard/logic/action-runner.ts';
import { proxyPoolTestKey } from '../src/features/proxy-pools/logic/proxy-pools-pure.ts';

const ok = <T>(data: T) => ({ ok: true as const, status: 200, data });

function deferred() {
  let resolve!: () => void;
  const promise = new Promise<void>((r) => {
    resolve = r;
  });
  return { promise, resolve };
}

async function rejectsWith(promise: Promise<unknown>, message: string): Promise<void> {
  let caught: unknown = null;
  try {
    await promise;
  } catch (error) {
    caught = error;
  }
  assert.equal(caught instanceof Error && caught.message === message, true);
}

describe('action-runner pending keys', () => {
  it('tracks a key while running and clears it after', async () => {
    const ui = createActionState();
    const gate = deferred();
    const task = runApiAction(
      ui,
      'save:config',
      async () => {
        await gate.promise;
        return ok(1);
      },
      { successNotice: 'saved' }
    );
    assert.equal(isPending(ui, 'save:config'), true);
    assert.equal(isPending(ui, 'save:retention'), false);
    assert.equal(ui.busy, true);
    gate.resolve();
    const result = await task;
    assert.equal(result.ok, true);
    assert.equal(ui.notice, 'saved');
    assert.equal(isPending(ui, 'save:config'), false);
    assert.equal(ui.busy, false);
  });

  it('matches by prefix at a colon boundary only', async () => {
    const ui = createActionState();
    const gate = deferred();
    const task = runApiAction(
      ui,
      'conn:12',
      async () => {
        await gate.promise;
        return ok(1);
      },
      { successNotice: 'ok' }
    );
    assert.equal(isPending(ui, 'conn'), true);
    assert.equal(isPending(ui, 'conn:'), true);
    assert.equal(isPending(ui, 'conn:12'), true);
    assert.equal(isPending(ui, 'conn:1'), false);
    assert.equal(isPending(ui, 'con'), false);
    gate.resolve();
    await task;
    assert.equal(isPending(ui, 'conn'), false);
  });

  it('clears the key when the action throws', async () => {
    const ui = createActionState();
    await rejectsWith(
      runApiAction(
        ui,
        'boom',
        async () => {
          throw new Error('x');
        },
        { successNotice: 'n' }
      ),
      'x'
    );
    assert.equal(isPending(ui, 'boom'), false);
    assert.equal(ui.busy, false);
    assert.deepEqual(ui.pending, []);
  });

  it('clears the key when the API result is an error', async () => {
    const ui = createActionState();
    const result = await runApiAction(
      ui,
      'k',
      async () => ({ ok: false as const, status: 500, error: 'bad' }),
      { successNotice: 'n' }
    );
    assert.equal(result.ok, false);
    assert.equal(ui.errorMsg, 'bad');
    assert.equal(ui.busy, false);
  });

  it('keeps independent keys independent and a doubled key until both finish', async () => {
    const ui = createActionState();
    const a = deferred();
    const b = deferred();
    const t1 = runApiAction(ui, 'a', async () => (await a.promise, ok(1)), { successNotice: '' });
    const t2 = runApiAction(ui, 'a', async () => (await b.promise, ok(1)), { successNotice: '' });
    const t3 = runApiAction(ui, 'b', async () => ok(1), { successNotice: '' });
    await t3;
    assert.equal(isPending(ui, 'b'), false);
    a.resolve();
    await t1;
    assert.equal(isPending(ui, 'a'), true);
    b.resolve();
    await t2;
    assert.equal(isPending(ui, 'a'), false);
    assert.equal(ui.busy, false);
  });

  it('keeps legacy two-argument form working', async () => {
    const ui = createActionState();
    const gate = deferred();
    const task = runApiAction(
      ui,
      async () => {
        await gate.promise;
        return ok(1);
      },
      { successNotice: 'done' }
    );
    assert.equal(ui.busy, true);
    gate.resolve();
    await task;
    assert.equal(ui.busy, false);
    assert.equal(ui.notice, 'done');
  });

  it('batch mutation tracks its key and clears on throw', async () => {
    const ui = createActionState();
    await rejectsWith(
      runBatchMutation(
        ui,
        ['1'],
        async () => {
          throw new Error('y');
        },
        { successNotice: () => 'n', onDone: async () => {}, key: 'bulk:aliases' }
      ),
      'y'
    );
    assert.equal(isPending(ui, 'bulk'), false);
    assert.equal(ui.busy, false);
  });
});

describe('runExclusive', () => {
  it('sets exclusive and busy, then clears', async () => {
    const ui = createActionState();
    const gate = deferred();
    const task = runExclusive(ui, async () => {
      await gate.promise;
      return 7;
    });
    assert.equal(ui.exclusive, true);
    assert.equal(ui.busy, true);
    assert.equal(ui.pending.length, 0);
    gate.resolve();
    assert.equal(await task, 7);
    assert.equal(ui.exclusive, false);
    assert.equal(ui.busy, false);
  });

  it('clears when the action throws', async () => {
    const ui = createActionState();
    await rejectsWith(
      runExclusive(ui, async () => {
        throw new Error('z');
      }),
      'z'
    );
    assert.equal(ui.exclusive, false);
    assert.equal(ui.busy, false);
  });

  it('keeps busy while a keyed action is still pending', async () => {
    const ui = createActionState();
    const gate = deferred();
    const keyed = runApiAction(ui, 'k', async () => (await gate.promise, ok(1)), {
      successNotice: ''
    });
    await runExclusive(ui, async () => {});
    assert.equal(ui.busy, true);
    gate.resolve();
    await keyed;
    assert.equal(ui.busy, false);
  });
});

describe('proxy pool row test key', () => {
  it('marks only the tested row as pending and clears it after a throw', async () => {
    const ui = createActionState();
    const gate = deferred();
    const running = runApiAction(
      ui,
      proxyPoolTestKey('a'),
      async () => {
        await gate.promise;
        return ok({});
      },
      { successNotice: 'done' }
    );
    assert.equal(isPending(ui, proxyPoolTestKey('a')), true);
    assert.equal(isPending(ui, proxyPoolTestKey('b')), false);
    gate.resolve();
    await running;
    assert.equal(isPending(ui, proxyPoolTestKey('a')), false);

    try {
      await runApiAction(
        ui,
        proxyPoolTestKey('a'),
        async () => {
          throw new Error('boom');
        },
        { successNotice: 'done' }
      );
    } catch {
      // expected
    }
    assert.equal(isPending(ui, proxyPoolTestKey('a')), false);
  });
});
