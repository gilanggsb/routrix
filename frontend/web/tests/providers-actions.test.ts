import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import { createActionState } from '../src/features/dashboard/logic/action-runner.ts';
import type { ProviderConnection } from '../src/lib/api-client.ts';
import { API_ROUTES } from '../src/lib/routes.ts';
import {
  buildConnectionPayload,
  buildDraftConnectionValidationPayload,
  buildProviderCatalog,
  filterModelRows,
  lastTestStatus,
  displayBaseUrl,
  providerLastTest,
  connectionStatus,
  latestStoredTest,
  storedConnectionTests,
  modelCapabilities,
  modelFamilies,
  runModelTests,
  connectionDraftFromModel,
  deleteConnectionAction,
  deleteEnvVarAction,
  headerRowError,
  hasExplicitPrefix,
  isSensitiveHeaderName,
  isValidProviderPrefix,
  suggestAutoPrefixBase,
  suggestUniqueAutoPrefix,
  testConnectionDraftAction,
  envInUseMessage,
  envVarNameError,
  normalizeEnvVarName,
  envViewState,
  saveEnvVarAction,
  deleteNodeAction,
  deleteProviderModelsAction,
  importProviderModelsAction,
  isConnectionLocked,
  isProviderBusy,
  isProviderLocked,
  reorderConnectionsAction,
  saveConnectionAction,
  saveNodeAction,
  testAllConnectionsAction,
  testConnectionAction,
  testNodeAction,
  testProviderModelAction,
  toggleConnectionActiveAction,
  toggleProviderActiveAction
} from '../src/features/providers/logic/providers.ts';

function connection(id: string, priority: number): ProviderConnection {
  return {
    id,
    provider: 'openai',
    authType: 'apikey',
    name: id,
    priority,
    isActive: true,
    data: { baseUrl: 'https://api.example.test/v1' }
  } as unknown as ProviderConnection;
}

const json = (body: unknown) =>
  new Response(JSON.stringify(body), { status: 200, headers: { 'content-type': 'application/json' } });

/** Stub fetch so every request sees the keys that are pending at that moment. */
async function pendingDuringRequest(
  run: (ui: ReturnType<typeof createActionState>) => Promise<unknown>,
  body: unknown = { valid: true, status: 200 }
): Promise<string[]> {
  const ui = createActionState();
  const seen = new Set<string>();
  const original = globalThis.fetch;
  globalThis.fetch = (async (input: RequestInfo | URL) => {
    const url = String(input);
    if (url === API_ROUTES.auth.csrf) return json({ csrfToken: 'csrf' });
    if (url === API_ROUTES.auth.session || url === API_ROUTES.auth.refresh) return json({});
    for (const key of ui.pending) seen.add(key);
    return new Response(JSON.stringify(body), {
      status: 200,
      headers: { 'content-type': 'application/json' }
    });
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
const saved = { connection: { id: 'c1', name: 'One' }, node: { id: 'n1', name: 'Node' } };

describe('provider action keys', () => {
  it('keeps connection actions under conn:<id>', async () => {
    const one = connection('c1', 1);
    assert.deepEqual(await pendingDuringRequest((ui) => testConnectionAction(ui, 'c1')), ['conn:c1']);
    assert.deepEqual(await pendingDuringRequest((ui) => deleteConnectionAction(ui, 'c1', done)), ['conn:c1']);
    assert.deepEqual(
      await pendingDuringRequest((ui) => toggleConnectionActiveAction(ui, one, false, done), saved),
      ['conn:c1']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => saveConnectionAction(ui, 'c1', {} as never, done), saved),
      ['conn:c1']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => saveConnectionAction(ui, null, {} as never, done), saved),
      ['conn:new']
    );
  });

  it('keeps provider-wide actions under provider:<id>:<action>', async () => {
    const list = [connection('c1', 1), connection('c2', 2)];
    assert.deepEqual(
      await pendingDuringRequest((ui) => toggleProviderActiveAction(ui, 'openai', list, false, done), saved),
      ['provider:openai:toggle']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => reorderConnectionsAction(ui, 'openai', list, 'c2', 'up', done), saved),
      ['provider:openai:reorder']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => testAllConnectionsAction(ui, 'openai', list)),
      ['provider:openai:test-all']
    );
    assert.deepEqual(
      await pendingDuringRequest(
        (ui) =>
          importProviderModelsAction(
            ui,
            'openai',
            [{ modelId: 'm', fullModel: 'oa/m', capabilities: ['chat'] }],
            done
          ),
        {}
      ),
      ['provider:openai:import']
    );
  });

  it('keeps node actions under the node provider', async () => {
    assert.deepEqual(await pendingDuringRequest((ui) => testNodeAction(ui, 'n1')), ['provider:n1:test-node']);
    assert.deepEqual(
      await pendingDuringRequest((ui) => deleteNodeAction(ui, 'n1', done), { deleted: true }),
      ['provider:n1:delete-node']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => saveNodeAction(ui, 'n1', {} as never, done), saved),
      ['provider:n1:save-node']
    );
    assert.deepEqual(
      await pendingDuringRequest((ui) => saveNodeAction(ui, null, {} as never, done), saved),
      ['node:new']
    );
  });

  it('tests each model under its own key and reports the outcome', async () => {
    let outcome = '';
    const keys = await pendingDuringRequest(async (ui) => {
      outcome = await testProviderModelAction(ui, 'oa/gpt-4o');
    }, {});
    assert.deepEqual(keys, ['test:model:oa/gpt-4o']);
    assert.equal(outcome, 'ok');
  });

  it('clears the key and reports an error when a probe says the target is invalid', async () => {
    const ui = createActionState();
    const original = globalThis.fetch;
    globalThis.fetch = (async (input: RequestInfo | URL) => {
      const url = String(input);
      if (url === API_ROUTES.auth.csrf) return json({ csrfToken: 'csrf' });
      if (url === API_ROUTES.auth.session || url === API_ROUTES.auth.refresh) return json({});
      return json({ valid: false, status: 503 });
    }) as typeof fetch;
    try {
      await testConnectionAction(ui, 'c1', 'One');
    } finally {
      globalThis.fetch = original;
    }
    assert.deepEqual(ui.pending, []);
    assert.equal(ui.notice, '');
    assert.ok(/check failed.*503/.test(ui.errorMsg));
  });
});

describe('provider lock helpers', () => {
  it('locks a row for its own key or its provider, not for a sibling', () => {
    const ui = createActionState();
    ui.pending.push('conn:c1');
    assert.equal(isConnectionLocked(ui, 'openai', 'c1'), true);
    assert.equal(isConnectionLocked(ui, 'openai', 'c2'), false);
    ui.pending.push('provider:openai:reorder');
    assert.equal(isConnectionLocked(ui, 'openai', 'c2'), true);
    assert.equal(isConnectionLocked(ui, 'claude', 'c9'), false);
  });

  it('holds back provider-wide actions while one connection is busy', () => {
    const ui = createActionState();
    const list = [{ id: 'c1' }, { id: 'c2' }];
    assert.equal(isProviderBusy(ui, 'openai', list), false);
    ui.pending.push('conn:c2');
    assert.equal(isProviderBusy(ui, 'openai', list), true);
    assert.equal(isProviderLocked(ui, 'openai'), false);
    assert.equal(isProviderBusy(ui, 'openai', [{ id: 'c3' }]), false);
  });

  it('does not match another provider by prefix', () => {
    const ui = createActionState();
    ui.pending.push('provider:openai-compatible:toggle');
    assert.equal(isProviderLocked(ui, 'openai'), false);
  });
});

describe('environment variables', () => {
  /** Stub fetch with one fixed API answer and record the API requests. */
  async function withResponse(status: number, body: unknown, run: () => Promise<void>) {
    const requests: { url: string; method?: string; body?: unknown; headers: Headers }[] = [];
    const original = globalThis.fetch;
    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (url === API_ROUTES.auth.csrf) return json({ csrfToken: 'csrf' });
      if (url === API_ROUTES.auth.session || url === API_ROUTES.auth.refresh) return json({});
      requests.push({ url, method: init?.method, body: init?.body, headers: new Headers(init?.headers) });
      return new Response(JSON.stringify(body), {
        status,
        headers: { 'content-type': 'application/json' }
      });
    }) as typeof fetch;
    try {
      await run();
    } finally {
      globalThis.fetch = original;
    }
    return requests;
  }

  it('validates names like the server does', () => {
    for (const name of ['A', 'X_1', 'A'.repeat(64)]) assert.equal(envVarNameError(name), '', name);
    for (const name of ['', '_A', '1A', 'a', 'Ab', 'A-B', 'A B', 'A'.repeat(65)]) {
      assert.ok(envVarNameError(name) !== '', name);
    }
  });

  it('rewrites a typed name to the stored form', () => {
    assert.equal(normalizeEnvVarName('test'), 'TEST');
    assert.equal(normalizeEnvVarName('team api-token'), 'TEAM_API_TOKEN');
    assert.equal(envVarNameError(normalizeEnvVarName('test')), '');
    assert.ok(envVarNameError(normalizeEnvVarName('1abc')) !== '');
  });

  it('picks the loading, error, empty or list state', () => {
    assert.equal(envViewState(true, '', 0), 'loading');
    assert.equal(envViewState(false, 'boom', 0), 'error');
    assert.equal(envViewState(false, '', 0), 'empty');
    assert.equal(envViewState(true, 'boom', 2), 'list');
  });

  it('names the connections that use a variable', () => {
    assert.equal(
      envInUseMessage('TOKEN', [{ name: 'One' }, { name: 'Two' }]),
      'TOKEN is used by One, Two. Remove it there first.'
    );
    assert.equal(envInUseMessage('TOKEN', []), 'TOKEN is used by a connection. Remove it there first.');
  });

  it('asks for the password, then sends it with the new value', async () => {
    const ui = createActionState();
    const first = await withResponse(403, { error: 'reauth_required' }, async () => {
      const step = await saveEnvVarAction(ui, null, 'TOKEN', 'secret', done);
      assert.equal(step?.error, '');
    });
    assert.equal(first[0].url, API_ROUTES.providerEnv);
    assert.equal(ui.errorMsg, '');

    const retry = await withResponse(200, { name: 'TOKEN' }, async () => {
      assert.equal(await saveEnvVarAction(ui, 'TOKEN', 'TOKEN', 'next', done, 'pw'), null);
    });
    assert.equal(retry[0].url, API_ROUTES.providerEnvByName('TOKEN'));
    assert.equal(retry[0].method, 'PUT');
    assert.equal(retry[0].headers.get('x-routrix-reauth-password'), 'pw');
    assert.equal(ui.notice, 'Updated variable "TOKEN".');
    assert.deepEqual(ui.pending, []);
  });

  it('keeps the password step after a wrong password', async () => {
    const ui = createActionState();
    await withResponse(401, { error: 'denied' }, async () => {
      const { step, inUse } = await deleteEnvVarAction(ui, 'TOKEN', done, 'bad');
      assert.equal(inUse, false);
      assert.ok(/not accepted/.test(step?.error ?? ''));
    });
  });

  it('reports a delete that is refused because the variable is in use', async () => {
    const ui = createActionState();
    await withResponse(409, { error: 'environment variable is in use' }, async () => {
      const result = await deleteEnvVarAction(ui, 'TOKEN', done, 'pw');
      assert.deepEqual(result, { step: null, inUse: true });
    });
    assert.equal(ui.errorMsg, '');
    assert.equal(ui.notice, '');
  });
});

describe('connection custom headers', () => {
  const stored = [
    { name: 'x-team', value: 'blue' },
    { name: 'x-team-token', value: '{{TEAM_TOKEN}}' }
  ];
  const editing = {
    ...connection('c1', 1),
    data: { baseUrl: 'https://api.example.test/v1', headers: stored }
  } as ProviderConnection;
  const row = (name: string, value = '', secret = false) => ({ name, value, secret });

  it('keeps stored headers through a draft and drops blank rows', () => {
    const draft = connectionDraftFromModel(editing);
    assert.deepEqual(draft.headers.map((header) => header.secret), [false, true]);
    draft.headers.push(row(''), row('', '', true));
    assert.deepEqual(buildConnectionPayload(draft, '').data.headers, stored);
    assert.equal('headers' in buildConnectionPayload(connectionDraftFromModel(null), '').data, false);
  });

  it('forces a variable for a sensitive name', () => {
    for (const name of ['x-token', 'Client-Secret', 'x-password', 'api-key', 'Cookie', 'X-ApiKey']) {
      assert.equal(isSensitiveHeaderName(name), true, name);
      assert.ok(headerRowError([row(name, 'literal')], 0) !== '', name);
      assert.equal(headerRowError([row(name, 'Bearer {{A}}')], 0), '', name);
    }
    assert.equal(headerRowError([row('x-team', 'blue')], 0), '');
    assert.equal(isSensitiveHeaderName('x-partition-key'), false);
  });

  it('rejects reserved, invalid, duplicate and incomplete rows', () => {
    for (const name of ['Authorization', 'x-api-key', 'anthropic-version', 'HOST', 'Content-Length', 'content-type', 'Transfer-Encoding']) {
      assert.ok(/reserved/.test(headerRowError([row(name, '{{A}}')], 0)), name);
    }
    assert.ok(headerRowError([row('a b', 'v')], 0) !== '');
    assert.ok(headerRowError([row('x-a', '1'), row('X-A', '2')], 1) !== '');
    assert.ok(headerRowError([row('x-a')], 0) !== '');
    assert.ok(headerRowError([row('', 'v')], 0) !== '');
    assert.equal(headerRowError([row('')], 0), '');
  });

  it('sends draft headers to a test only when they replace the stored ones', () => {
    const draft = connectionDraftFromModel(editing);
    assert.deepEqual(buildDraftConnectionValidationPayload(editing, draft, ''), { connectionId: 'c1' });
    draft.headers = [];
    assert.deepEqual(buildDraftConnectionValidationPayload(editing, draft, ''), {
      connectionId: 'c1',
      headers: []
    });
    draft.headers = [row('x-team', 'red')];
    assert.deepEqual(buildDraftConnectionValidationPayload(null, draft, '').headers, [
      { name: 'x-team', value: 'red' }
    ]);
  });

  it('asks for the password on create and draft test, then sends it', async () => {
    const draft = { ...connectionDraftFromModel(editing), id: 'c2', name: 'New' };
    const payload = buildConnectionPayload(draft, 'sk-unit');
    const sent: (string | null)[] = [];
    const original = globalThis.fetch;
    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (url === API_ROUTES.auth.csrf) return json({ csrfToken: 'csrf' });
      if (url === API_ROUTES.auth.session || url === API_ROUTES.auth.refresh) return json({});
      const password = new Headers(init?.headers).get('x-routrix-reauth-password');
      sent.push(password);
      if (password) return json({ valid: false, status: 503, connection: saved.connection });
      return new Response(JSON.stringify({ error: 'reauth_required' }), {
        status: 403,
        headers: { 'content-type': 'application/json' }
      });
    }) as typeof fetch;
    try {
      const ui = createActionState();
      for (const run of [
        (password: string) => saveConnectionAction(ui, null, payload, done, password),
        (password: string) => testConnectionDraftAction(ui, null, draft, 'sk-unit', password)
      ]) {
        assert.ok(/secret in a header/.test((await run(''))?.reason ?? ''));
        assert.equal(await run('pw'), null);
      }
      // A failed probe after the password goes to the banner, not to the password step.
      assert.ok(/check failed.*503/.test(ui.errorMsg));
    } finally {
      globalThis.fetch = original;
    }
    assert.deepEqual(sent, [null, 'pw', null, 'pw']);
  });
});

describe('test all connections results', () => {
  it('reports each active connection', async () => {
    const original = globalThis.fetch;
    const results: Array<[string, boolean]> = [];
    let calls = 0;
    globalThis.fetch = async (input) => {
      if (String(input).includes('csrf')) return Response.json({ csrfToken: 't' });
      calls += 1;
      return Response.json({ valid: calls === 1, status: calls === 1 ? 200 : 401 });
    };
    try {
      await testAllConnectionsAction(
        createActionState(),
        'openai',
        [connection('a', 1), connection('b', 2)],
        (id, result) => results.push([id, result.ok])
      );
    } finally {
      globalThis.fetch = original;
    }
    assert.deepEqual(results, [['a', true], ['b', false]]);
  });
});

describe('models panel', () => {
  const row = (id: string) => ({
    id,
    fullModel: 'oa/' + id,
    aliasKey: 'oa/' + id,
    aliasBadge: null,
    source: 'alias' as const
  });
  const meta = (family: string, capabilities: string[]) => ({ family, capabilities, lastTest: null });
  const rows = [row('gpt-4o'), row('o3'), row('plain')];
  const known = {
    'oa/gpt-4o': meta('GPT-4o', ['chat', 'vision']),
    'oa/o3': meta('o-series', ['chat', 'reasoning', 'vision'])
  };
  const ids = (filter: { query?: string; family?: string; capabilities?: string[] }) =>
    filterModelRows(rows, known, { query: '', family: '', capabilities: [], ...filter }).map((r) => r.id);

  it('needs every picked capability', () => {
    assert.deepEqual(ids({ capabilities: ['vision'] }), ['gpt-4o', 'o3']);
    assert.deepEqual(ids({ capabilities: ['vision', 'reasoning'] }), ['o3']);
    assert.deepEqual(ids({ capabilities: ['chat'], family: 'Others' }), ['plain']);
    assert.deepEqual(ids({ query: 'GPT' }), ['gpt-4o']);
  });

  it('orders families as Claude, GPT, Gemini, DeepSeek, GLM, Kimi, Others', () => {
    const sample = [
      row('llama-3.3'),
      row('kimi-k2'),
      row('glm-4.5'),
      row('deepseek-r1'),
      row('gemini-2.5-pro'),
      row('gpt-5'),
      row('claude-sonnet-4'),
      row('no-meta')
    ];
    const sampleMeta = {
      'oa/llama-3.3': meta('Others', ['chat']),
      'oa/kimi-k2': meta('Kimi', ['chat']),
      'oa/glm-4.5': meta('GLM', ['chat']),
      'oa/deepseek-r1': meta('DeepSeek', ['chat']),
      'oa/gemini-2.5-pro': meta('Gemini', ['chat']),
      'oa/gpt-5': meta('GPT', ['chat']),
      'oa/claude-sonnet-4': meta('Claude', ['chat'])
    };
    assert.deepEqual(
      modelFamilies(sample, sampleMeta).map((item) => [item.family, item.count]),
      [
        ['Claude', 1],
        ['GPT', 1],
        ['Gemini', 1],
        ['DeepSeek', 1],
        ['GLM', 1],
        ['Kimi', 1],
        ['Others', 2]
      ]
    );
  });

  it('shows unknown capabilities as chat only', () => {
    assert.deepEqual(modelCapabilities(['magic']).map((cap) => cap.id), ['chat']);
    assert.deepEqual(modelCapabilities(undefined).map((cap) => cap.id), ['chat']);
  });

  it('runs three tests at a time and starts none after a stop', async () => {
    const started: string[] = [];
    const release: Array<() => void> = [];
    const results: string[] = [];
    let stopped = false;
    const run = runModelTests(['a', 'b', 'c', 'd', 'e'], {
      test: () => new Promise<boolean>((resolve) => release.push(() => resolve(true))),
      stopped: () => stopped,
      onStart: (model) => started.push(model),
      onResult: (model) => results.push(model)
    });
    assert.deepEqual(started, ['a', 'b', 'c']);
    stopped = true;
    for (const done of release) done();
    await run;
    assert.deepEqual(started, ['a', 'b', 'c']);
    assert.deepEqual(results, ['a', 'b', 'c']);
  });

  it('describes the last test', () => {
    const now = Date.parse('2026-12-28T12:00:00Z');
    assert.equal(lastTestStatus(null, now).text, 'Not tested');
    assert.equal(lastTestStatus({ ok: true, at: '2026-12-28T11:58:00Z', error: '' }, now).text, 'Passed 2 min ago');
    assert.equal(lastTestStatus({ ok: false, at: '', error: '404 not found' }, now).text, '404 not found');
  });

  it('takes a saved prefix for a provider', () => {
    const catalog = buildProviderCatalog([connection('c1', 1)], [], { openai: 'oa' });
    assert.equal(catalog.builtinCards.find((card) => card.id === 'openai')?.prefix, 'oa');
  });
});

describe('provider header facts', () => {
  it('shows a base URL without scheme and trailing slash', () => {
    assert.equal(displayBaseUrl('https://example.com/v1/'), 'example.com/v1');
    assert.equal(displayBaseUrl('not a url'), 'not a url');
  });

  it('names the last test result', () => {
    assert.equal(providerLastTest(undefined).text, 'Not tested');
    assert.equal(providerLastTest({ ok: true, message: '' }).text, 'Passed');
    const failed = providerLastTest({ ok: false, message: 'Node "n" check failed (HTTP 502).' });
    assert.deepEqual([failed.tone, failed.text], ['err', 'Failed · 502']);
  });

  it('shows stored results with their age, the latest one in the header', () => {
    const now = Date.parse('2026-12-29T12:00:00Z');
    const passed = { ok: true, status: 200, error: '', testedAt: '2026-12-29T11:55:00Z' };
    const failed = { ok: false, status: 502, error: '', testedAt: '2026-12-29T10:00:00Z' };
    const stored = storedConnectionTests([
      { ...connection('c1', 1), lastTest: failed },
      connection('c2', 2)
    ]);
    assert.deepEqual(Object.keys(stored), ['c1']);
    assert.equal(connectionStatus(true, stored.c1).text, 'Failed · 502');
    assert.equal(providerLastTest(stored.c1, now).text, 'Failed · 502 · 2 h ago');

    const node = { id: 'n', type: 'openai-compatible', name: 'n', data: {}, createdAt: '', updatedAt: '' };
    const latest = latestStoredTest({
      node: { ...node, lastTest: passed },
      connections: [{ ...connection('c1', 1), lastTest: failed }]
    });
    assert.equal(providerLastTest(latest, now).text, 'Passed · 5 m ago');
    assert.equal(latestStoredTest({ node, connections: [connection('c2', 2)] }), undefined);
  });
});

describe('bulk delete provider models', () => {
  it('returns early without fetch when aliases array is empty', async () => {
    const ui = createActionState();
    let called = false;
    const original = globalThis.fetch;
    globalThis.fetch = (async () => {
      called = true;
      return json({});
    }) as typeof fetch;
    try {
      const ok = await deleteProviderModelsAction(ui, 'openai', [], false, done);
      assert.equal(ok, false);
      assert.equal(called, false);
      assert.deepEqual(ui.pending, []);
    } finally {
      globalThis.fetch = original;
    }
  });

  it('posts to bulk-delete under provider:<id>:delete-models and formats cleanup notice', async () => {
    const ui = createActionState();
    const seenPending = new Set<string>();
    const requests: { url: string; method?: string; body?: unknown }[] = [];
    let refreshed = 0;
    const original = globalThis.fetch;
    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      if (url === API_ROUTES.auth.csrf) return json({ csrfToken: 'csrf' });
      if (url === API_ROUTES.auth.session || url === API_ROUTES.auth.refresh) return json({});
      for (const key of ui.pending) seenPending.add(key);
      requests.push({ url, method: init?.method, body: JSON.parse(String(init?.body ?? '{}')) });
      return json({
        deleted: ['oa/gpt-4o', 'oa/gpt-4.1'],
        deletedCount: 2,
        notFound: [],
        removedAliases: ['short-gpt'],
        updatedCombos: ['smart']
      });
    }) as typeof fetch;
    try {
      const ok = await deleteProviderModelsAction(
        ui,
        'openai',
        ['oa/gpt-4o', 'oa/gpt-4.1'],
        true,
        async () => {
          refreshed += 1;
        }
      );
      assert.equal(ok, true);
    } finally {
      globalThis.fetch = original;
    }
    assert.deepEqual([...seenPending], ['provider:openai:delete-models']);
    assert.equal(refreshed, 1);
    assert.deepEqual(requests, [
      {
        url: API_ROUTES.modelAliasBulkDelete,
        method: 'POST',
        body: { aliases: ['oa/gpt-4o', 'oa/gpt-4.1'], cleanupReferences: true }
      }
    ]);
    assert.equal(ui.notice, 'Removed 2 models. Cleaned up 1 alias and 1 combo.');
    assert.deepEqual(ui.pending, []);
  });
});

describe('provider auto-prefix helpers', () => {
  it('matches backend short auto-prefix rules for generic words, distinct words, and fallbacks', () => {
    for (const [name, expected] of [
      ['Weize Router', 'weize'],
      ['Weize Router Premium', 'weize-prem'],
      ['Weize Router Pro', 'weize-pro'],
      ['Acme Proxy Fast', 'acme-fast'],
      ['DeepSeek Cloud', 'deepseek'],
      ['AI Proxy', 'ai-prox'],
      ['---', 'node'],
      ['SuperLongProviderName API', 'superlongpro']
    ] as const) {
      assert.equal(suggestAutoPrefixBase(name, 'node'), expected, name);
    }
  });

  it('deduplicates case-insensitively and enforces 64-char limit', () => {
    assert.equal(suggestUniqueAutoPrefix('Weize Router', ['WEIZE', 'weize-2']), 'weize-3');
    assert.equal(suggestUniqueAutoPrefix('Weize Router Premium', ['weize']), 'weize-prem');
    const longTaken = 'a'.repeat(64);
    const deduped = suggestUniqueAutoPrefix(longTaken, [longTaken]);
    assert.ok(deduped.length <= 64);
    assert.equal(isValidProviderPrefix(deduped), true);
  });

  it('validates prefix syntax and detects explicit card prefixes', () => {
    assert.equal(isValidProviderPrefix('weize-prem'), true);
    assert.equal(isValidProviderPrefix('a/b'), false);
    assert.equal(isValidProviderPrefix('-bad'), false);
    assert.equal(isValidProviderPrefix(''), false);
    assert.equal(isValidProviderPrefix('a'.repeat(65)), false);
    assert.equal(hasExplicitPrefix({ prefix: 'weize' }), true);
    assert.equal(hasExplicitPrefix({ prefix: '   ' }), false);
  });

  it('includes prefix in connection payload only when enabled and non-empty', () => {
    const draft = { ...connectionDraftFromModel(null), name: 'Primary', prefix: ' oa ' };
    assert.equal(buildConnectionPayload(draft, 'sk-1').prefix, 'oa');
    assert.equal('prefix' in buildConnectionPayload(draft, 'sk-1', { includePrefix: false }), false);
    assert.equal('prefix' in buildConnectionPayload({ ...draft, prefix: '  ' }, 'sk-1'), false);
  });
});
