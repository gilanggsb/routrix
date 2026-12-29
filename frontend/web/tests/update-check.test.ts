import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import {
  checkUpdateAction,
  createUpdateUiState,
  currentVersionLabel,
  loadBuildInfoAction,
  updateCommand,
  updateStatusText,
  type UpdateDeps
} from '../src/features/settings/logic/update-check.ts';
import type { UpdateCheck } from '../src/features/settings/services/settings-api.ts';

const notesUrl = 'https://github.com/gilanggsb/routrix/releases/tag/v1.3.0';
const newer: UpdateCheck = { current: '1.2.0', latest: '1.3.0', updateAvailable: true, notesUrl };

function deps(over: Partial<UpdateDeps> = {}): UpdateDeps {
  return {
    version: async () => ({
      ok: true,
      status: 200,
      data: { version: '1.2.0', commit: 'abc', channel: 'release' }
    }),
    check: async () => ({ ok: true, status: 200, data: newer }),
    ...over
  };
}

describe('update check', () => {
  it('names the running build', () => {
    assert.equal(currentVersionLabel(null), 'unknown');
    assert.equal(
      currentVersionLabel({ version: '1.2.0', commit: 'abc', channel: 'release' }),
      '1.2.0'
    );
    assert.equal(currentVersionLabel({ version: null, commit: null, channel: 'local' }), 'local build');
    assert.equal(
      currentVersionLabel({ version: null, commit: '0123456789abcdef', channel: 'local' }),
      'local build (0123456)'
    );
    assert.equal(
      currentVersionLabel({ version: null, commit: '0123456789abcdef-dirty', channel: 'local' }),
      'local build (0123456-dirty)'
    );
  });

  it('says whether there is something to install', () => {
    assert.equal(updateStatusText(newer), 'Version 1.3.0 is available.');
    assert.equal(
      updateStatusText({ ...newer, current: '1.3.0', updateAvailable: false }),
      'No newer release. The latest release is 1.3.0.'
    );
    assert.equal(
      updateStatusText({ ...newer, current: null, updateAvailable: false }),
      'The latest release is 1.3.0. A local build is not compared with it.'
    );
    assert.equal(updateCommand('1.3.0'), 'make update VERSION=1.3.0');
  });

  it('loads the build info and reports a failure', async () => {
    const ui = createUpdateUiState();
    await loadBuildInfoAction(ui, deps());
    assert.equal(ui.build?.version, '1.2.0');
    assert.equal(ui.buildError, '');

    const failed = createUpdateUiState();
    await loadBuildInfoAction(
      failed,
      deps({ version: async () => ({ ok: false, status: 404, error: 'not found' }) })
    );
    assert.equal(failed.build, null);
    assert.equal(failed.buildError, 'not found');
  });

  it('keeps the result of a check and clears the busy flag', async () => {
    const ui = createUpdateUiState();
    const busy: boolean[] = [];
    await checkUpdateAction(
      ui,
      deps({
        check: async () => {
          busy.push(ui.checking);
          return { ok: true, status: 200, data: newer };
        }
      })
    );
    assert.deepEqual(busy, [true]);
    assert.equal(ui.checking, false);
    assert.deepEqual(ui.result, newer);
    assert.equal(ui.errorMsg, '');
  });

  it('shows the server error and drops the old result', async () => {
    const ui = createUpdateUiState();
    ui.result = newer;
    await checkUpdateAction(
      ui,
      deps({ check: async () => ({ ok: false, status: 502, error: 'Could not reach GitHub.' }) })
    );
    assert.equal(ui.result, null);
    assert.equal(ui.errorMsg, 'Could not reach GitHub.');
    assert.equal(ui.checking, false);
  });

  it('ignores a second click while a check runs', async () => {
    const ui = createUpdateUiState();
    let calls = 0;
    const check: UpdateDeps['check'] = async () => {
      calls += 1;
      return { ok: true, status: 200, data: newer };
    };
    await Promise.all([checkUpdateAction(ui, deps({ check })), checkUpdateAction(ui, deps({ check }))]);
    assert.equal(calls, 1);
  });
});
