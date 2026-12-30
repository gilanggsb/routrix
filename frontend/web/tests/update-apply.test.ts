import assert from 'node:assert/strict';
import { describe, it } from 'node:test';
import {
  createApplyUiState,
  loadUpdaterAction,
  startUpdateAction,
  watchUpdate,
  LONG_TIMEOUT_MS,
  PICKUP_TIMEOUT_MS,
  type ApplyDeps,
  type UpdateRun
} from '../src/features/settings/logic/update-apply.ts';
import type { HelperStatus } from '../src/features/settings/services/settings-api.ts';

function status(
  state: HelperStatus['state'],
  updatedAt: number,
  extra: Partial<HelperStatus> = {}
): HelperStatus {
  return {
    state,
    step: null,
    from: '1.2.0',
    to: '1.3.0',
    message: `helper says ${state}`,
    updatedAt,
    ...extra
  };
}

const OLD = status('succeeded', 100);

type Answer = HelperStatus | null | number;

/** A fake clock, server and storage. Each poll takes the next answer; the last one repeats. */
function fakeDeps(answers: Answer[], options: { requested?: boolean; post?: number } = {}) {
  let clock = 0;
  let run: UpdateRun | null = null;
  const passwords: string[] = [];
  const progress: string[] = [];
  const deps: ApplyDeps = {
    status: async () => {
      const answer = answers.length > 1 ? (answers.shift() as Answer) : answers[0];
      if (typeof answer === 'number') return { ok: false, status: answer, error: 'down' };
      const data = { available: true, requested: options.requested ?? false, status: answer };
      return { ok: true, status: 200, data };
    },
    request: async (password) => {
      passwords.push(password);
      const code = options.post ?? 202;
      if (code !== 202) return { ok: false, status: code, error: `server ${code}` };
      return { ok: true, status: 202, data: {} };
    },
    sleep: async (ms) => {
      clock += ms;
    },
    now: () => clock,
    store: {
      load: () => run,
      save: (next) => {
        run = next;
      },
      clear: () => {
        run = null;
      }
    }
  };
  return { deps, passwords, progress, elapsed: () => clock, stored: () => run };
}

const newRun: UpdateRun = { version: '1.3.0', baseline: OLD };
const signal = () => new AbortController().signal;

describe('update now', () => {
  it('a password is required and a wrong one writes no run', async () => {
    const ui = createApplyUiState();
    const empty = fakeDeps([OLD]);
    assert.equal(await startUpdateAction(ui, '', '1.3.0', empty.deps), null);
    assert.ok(/Enter the dashboard password/.test(ui.errorMsg));
    assert.equal(empty.passwords.length, 0);

    const wrong = fakeDeps([OLD], { post: 401 });
    assert.equal(await startUpdateAction(ui, 'nope', '1.3.0', wrong.deps), null);
    assert.equal(ui.errorMsg, 'The password is incorrect.');
    assert.equal(ui.exclusive, false);
    assert.equal(wrong.stored(), null);
  });

  it('a refused update shows the reason from the server', async () => {
    for (const code of [409, 501, 500]) {
      const ui = createApplyUiState();
      const fake = fakeDeps([OLD], { post: code });
      assert.equal(await startUpdateAction(ui, 'right', '1.3.0', fake.deps), null);
      assert.equal(ui.errorMsg, `server ${code}`);
    }
  });

  it('an accepted update remembers the status from before the request', async () => {
    const ui = createApplyUiState();
    const fake = fakeDeps([OLD]);
    assert.deepEqual(await startUpdateAction(ui, 'right', '1.3.0', fake.deps), newRun);
    assert.deepEqual(fake.stored(), newRun);
    assert.equal(ui.exclusive, true);
    assert.ok(/Waiting for the update helper/.test(ui.progress));
  });

  it('an old result is never shown as the result of this run', async () => {
    const ui = createApplyUiState();
    const fake = fakeDeps([OLD]);
    await watchUpdate(ui, newRun, signal(), fake.deps);
    assert.equal(ui.outcome?.kind, 'stalled');
    assert.ok(/has not started/.test(ui.outcome?.message ?? ''));
    assert.ok(fake.elapsed() >= PICKUP_TIMEOUT_MS && fake.elapsed() < LONG_TIMEOUT_MS);
    assert.equal(ui.exclusive, false);
    assert.equal(fake.stored(), null);
  });

  it('steps are shown in words and server downtime is expected', async () => {
    const ui = createApplyUiState();
    const seen: string[] = [];
    const fake = fakeDeps([
      status('running', 101, { step: 'download' }),
      status('running', 102, { step: 'backup' }),
      503,
      502,
      status('succeeded', 103)
    ]);
    const sleep = fake.deps.sleep;
    fake.deps.sleep = async (ms, abort) => {
      seen.push(ui.progress);
      await sleep(ms, abort);
    };
    await watchUpdate(ui, newRun, signal(), fake.deps);
    assert.ok(/Downloading/.test(seen[0]));
    assert.ok(/backing up/.test(seen[1]));
    assert.ok(/not answering/.test(seen[2]));
    assert.equal(ui.outcome?.kind, 'succeeded');
    assert.ok(/Updated to version 1\.3\.0/.test(ui.outcome?.message ?? ''));
    assert.equal(ui.exclusive, false);
    assert.equal(fake.stored(), null);
  });

  it('a rollback and a failure show the helper message', async () => {
    for (const state of ['rolled_back', 'failed'] as const) {
      const ui = createApplyUiState();
      const fake = fakeDeps([status(state, 101)]);
      await watchUpdate(ui, newRun, signal(), fake.deps);
      assert.deepEqual(ui.outcome, { kind: state, message: `helper says ${state}` });
    }
  });

  it('a long silence stops the polling with the manual command', async () => {
    for (const silent of [status('running', 101, { step: 'download' }), 503] as Answer[]) {
      const ui = createApplyUiState();
      const fake = fakeDeps([silent]);
      await watchUpdate(ui, newRun, signal(), fake.deps);
      assert.equal(ui.outcome?.kind, 'stalled');
      assert.ok(/longer than expected/.test(ui.outcome?.message ?? ''));
      assert.equal(ui.outcome?.command, 'make update VERSION=1.3.0');
      assert.ok(fake.elapsed() >= LONG_TIMEOUT_MS);
    }
  });

  it('a lost session asks to sign in and keeps the run for afterwards', async () => {
    const ui = createApplyUiState();
    const fake = fakeDeps([401]);
    fake.deps.store.save(newRun);
    await watchUpdate(ui, newRun, signal(), fake.deps);
    assert.ok(/Sign in again/.test(ui.outcome?.message ?? ''));
    assert.deepEqual(fake.stored(), newRun);
  });

  it('leaving the page stops the polling', async () => {
    const ui = createApplyUiState();
    const fake = fakeDeps([status('running', 101)]);
    const controller = new AbortController();
    fake.deps.sleep = async () => controller.abort();
    await watchUpdate(ui, newRun, controller.signal, fake.deps);
    assert.equal(ui.outcome, null);
  });

  it('page load shows the result of a run from before the sign-in', async () => {
    const ui = createApplyUiState();
    const fake = fakeDeps([status('rolled_back', 101)]);
    fake.deps.store.save(newRun);
    await loadUpdaterAction(ui, signal(), fake.deps);
    assert.equal(ui.outcome?.kind, 'rolled_back');
  });

  it('page load resumes a running or waiting update', async () => {
    const running = createApplyUiState();
    const fake = fakeDeps([
      status('running', 101, { step: 'start' }),
      status('running', 101, { step: 'start' }),
      status('succeeded', 102)
    ]);
    await loadUpdaterAction(running, signal(), fake.deps);
    assert.equal(running.outcome?.kind, 'succeeded');

    const waiting = createApplyUiState();
    await loadUpdaterAction(waiting, signal(), fakeDeps([OLD], { requested: true }).deps);
    assert.ok(/has not started/.test(waiting.outcome?.message ?? ''));
  });

  it('the manual command never names the version of an earlier run', async () => {
    const ui = createApplyUiState();
    await loadUpdaterAction(ui, signal(), fakeDeps([OLD], { requested: true }).deps);
    assert.equal(ui.outcome?.command, 'make update VERSION=<version>');

    const newer = createApplyUiState();
    const fake = fakeDeps([status('running', 101, { step: 'download', to: '1.4.0' })]);
    await watchUpdate(newer, { version: null, baseline: OLD }, signal(), fake.deps);
    assert.equal(newer.outcome?.command, 'make update VERSION=1.4.0');
  });

  it('page load leaves an old finished update alone', async () => {
    const ui = createApplyUiState();
    await loadUpdaterAction(ui, signal(), fakeDeps([OLD]).deps);
    assert.equal(ui.outcome, null);
    assert.equal(ui.exclusive, false);
    assert.equal(ui.helper?.available, true);
  });
});
