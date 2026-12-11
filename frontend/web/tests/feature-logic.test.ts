import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import {
  createActionState,
  formatActionError,
  runApiAction
} from '../src/features/dashboard/logic/action-runner.ts';
import {
  DASHBOARD_NAV_ITEMS,
  healthStatusText,
  probeHealth
} from '../src/features/dashboard/logic/shell.ts';
import {
  buildConnectionPayload,
  buildNodePayload,
  connectionDraftFromModel,
  nodeDraftFromModel
} from '../src/features/providers/logic/providers-pure.ts';
import { buildApiKeyPayload, keyDraftFromMeta } from '../src/features/keys/logic/keys-pure.ts';
import {
  buildComboPayload,
  comboDraftFromModel,
  formatComboModels,
  parseComboModels
} from '../src/features/models/logic/models-pure.ts';
import {
  buildProxyPoolPayload,
  poolDraftFromModel
} from '../src/features/proxy-pools/logic/proxy-pools-pure.ts';
import {
  buildPricingEntries,
  formatCostUsd,
  formatDetailJson,
  formatTokensSummary,
  parsePricingDraft,
  toggleSelectedDetail
} from '../src/features/usage/logic/usage-pure.ts';
import {
  buildExportSummary,
  detectImportBundleFormat,
  parseImportPayload,
  parseSettingsObject,
  summarizeImportCandidate
} from '../src/features/settings/logic/settings-pure.ts';
import {
  buildChatCompletionRequest,
  collectSelectableModels,
  extractChatResponse,
  extractSseDelta,
  parseSseEvents
} from '../src/features/dashboard/logic/chat-pure.ts';
import { API_ROUTES, APP_ROUTES, AUTH_HEADERS } from '../src/lib/routes.ts';
import { apiRequest } from '../src/lib/api-client.ts';
import { authenticatedMutation, getSession, refreshSession } from '../src/features/auth/services/auth-api.ts';
import { submitChat } from '../src/features/auth/logic/session.ts';
import { sendGatewayChatAction } from '../src/features/dashboard/logic/chat.ts';

describe('dashboard action runner and shell logic', () => {
  it('formats 400 errors with prefix and keeps other status errors as-is', () => {
    assert.equal(formatActionError({ status: 400, error: 'Bad URL' }), 'Request rejected (400): Bad URL');
    assert.equal(formatActionError({ status: 500, error: 'Internal failure' }), 'Internal failure');
  });

  it('runApiAction manages busy, notice, errorMsg, and onSuccess across outcomes', async () => {
    const ui = createActionState();
    ui.errorMsg = 'stale error';
    let reloaded = false;

    const okResult = await runApiAction(
      ui,
      async () => ({ ok: true, status: 200, data: { id: 'conn-1' } }),
      {
        successNotice: (data) => `Saved ${data.id}`,
        onSuccess: async () => {
          reloaded = true;
        }
      }
    );

    assert.equal(okResult.ok, true);
    assert.equal(reloaded, true);
    assert.equal(ui.busy, false);
    assert.equal(ui.errorMsg, '');
    assert.equal(ui.notice, 'Saved conn-1');

    let calledOnFailure = false;
    const failResult = await runApiAction(
      ui,
      async () => ({ ok: false, status: 400, error: 'SSRF blocked' }),
      {
        successNotice: 'Should not appear',
        onSuccess: async () => {
          calledOnFailure = true;
        }
      }
    );

    assert.equal(failResult.ok, false);
    assert.equal(calledOnFailure, false);
    assert.equal(ui.busy, false);
    assert.equal(ui.notice, '');
    assert.equal(ui.errorMsg, 'Request rejected (400): SSRF blocked');
  });

  it('exposes all dashboard nav items and maps health status copy & 204 probe', async () => {
    assert.equal(DASHBOARD_NAV_ITEMS.length, 8);
    assert.equal(new Set(DASHBOARD_NAV_ITEMS.map((i) => i.href)).size, 8);
    assert.equal(healthStatusText(null), 'Checking…');
    assert.equal(healthStatusText(true), 'API Healthy (204)');
    assert.equal(healthStatusText(false), 'Health Unreachable');

    assert.equal(await probeHealth((async () => new Response(null, { status: 204 })) as typeof fetch), true);
    assert.equal(await probeHealth((async () => new Response(null, { status: 503 })) as typeof fetch), false);
    assert.equal(
      await probeHealth((async () => {
        throw new Error('network down');
      }) as typeof fetch),
      false
    );
  });
});

describe('providers and keys pure logic', () => {
  it('builds connection draft without secret echo and omits blank optional fields from payload', () => {
    const draft = connectionDraftFromModel({
      id: 'c1',
      provider: 'openai',
      authType: 'apikey',
      name: 'OpenAI',
      email: null,
      priority: 2,
      isActive: true,
      data: { baseUrl: 'https://api.openai.com/v1', apiKey: 'should-never-appear' },
      createdAt: '',
      updatedAt: ''
    });
    assert.equal(draft.apiKey, '');

    const payloadWithoutSecret = buildConnectionPayload(
      { ...draft, id: ' c1 ', proxyUrl: '   ', priority: 0 },
      '   '
    );
    assert.equal(payloadWithoutSecret.id, 'c1');
    assert.equal(payloadWithoutSecret.priority, 1);
    assert.deepEqual(payloadWithoutSecret.data, { baseUrl: 'https://api.openai.com/v1' });

    const payloadWithSecret = buildConnectionPayload(
      { ...draft, proxyUrl: ' https://proxy.example.com:8443 ' },
      ' sk-secret '
    );
    assert.deepEqual(payloadWithSecret.data, {
      baseUrl: 'https://api.openai.com/v1',
      proxyUrl: 'https://proxy.example.com:8443',
      apiKey: 'sk-secret'
    });
  });

  it('builds provider node draft and trimmed payload', () => {
    const draft = nodeDraftFromModel(null);
    const payload = buildNodePayload({
      ...draft,
      id: ' n1 ',
      type: ' openai-compatible ',
      name: ' Local Node ',
      baseUrl: ' https://api.openai.com/v1 ',
      proxyUrl: ''
    });
    assert.deepEqual(payload, {
      id: 'n1',
      type: 'openai-compatible',
      name: 'Local Node',
      data: { baseUrl: 'https://api.openai.com/v1' }
    });
  });

  it('builds api key draft and converts blank accessAllow to null', () => {
    const draft = keyDraftFromMeta(null);
    const payload = buildApiKeyPayload(
      { ...draft, id: ' k1 ', name: ' Key 1 ', accessAllow: '   ' },
      ' rk-plain '
    );
    assert.deepEqual(payload, {
      id: 'k1',
      name: 'Key 1',
      plaintextKey: 'rk-plain',
      isActive: true,
      accessRestricted: false,
      accessAllow: null
    });
  });
});

describe('models and proxy-pools pure logic', () => {
  it('parses and formats combo models accurately', () => {
    assert.deepEqual(parseComboModels(' openai/gpt-4o , , claude/sonnet '), [
      'openai/gpt-4o',
      'claude/sonnet'
    ]);
    assert.equal(formatComboModels(['openai/gpt-4o', { id: 'nested' }]), 'openai/gpt-4o, {"id":"nested"}');

    const draft = comboDraftFromModel({
      id: 'combo-1',
      name: 'smart-default',
      kind: 'round-robin',
      models: ['openai/gpt-4o', 'claude/sonnet'],
      createdAt: '',
      updatedAt: ''
    });
    const payload = buildComboPayload({ ...draft, name: ' smart-default ', modelsText: 'a, b, ' });
    assert.deepEqual(payload, {
      id: 'combo-1',
      name: 'smart-default',
      kind: 'round-robin',
      models: ['a', 'b']
    });
  });

  it('builds proxy pool draft without echoing password and omits empty secret/status', () => {
    const draft = poolDraftFromModel({
      id: 'pool-1',
      isActive: false,
      testStatus: null,
      data: { proxyUrl: 'https://proxy.example.com:8443' },
      createdAt: '',
      updatedAt: ''
    });
    assert.equal(draft.password, '');

    const payload = buildProxyPoolPayload({ ...draft, testStatus: '  ' }, '');
    assert.deepEqual(payload, {
      id: 'pool-1',
      isActive: false,
      testStatus: null,
      data: { proxyUrl: 'https://proxy.example.com:8443' }
    });

    const withPass = buildProxyPoolPayload({ ...draft, testStatus: 'ok' }, ' p@ss ');
    assert.deepEqual(withPass.data, {
      proxyUrl: 'https://proxy.example.com:8443',
      password: 'p@ss'
    });
    assert.equal(withPass.testStatus, 'ok');
  });
});

describe('usage and settings pure logic', () => {
  it('formats usage stats and toggles detail selection', () => {
    assert.equal(formatTokensSummary(null), '0 / 0');
    assert.equal(formatCostUsd(null), '$0.0000');

    const stats = {
      totalRequests: 3,
      totalPromptTokens: 120,
      totalCompletionTokens: 45,
      totalCost: 0.123456,
      daily: [],
      history: []
    };
    assert.equal(formatTokensSummary(stats), '120 / 45');
    assert.equal(formatCostUsd(stats), '$0.1235');

    const detA = {
      id: '1',
      timestamp: 't1',
      provider: 'openai',
      model: 'm1',
      connectionId: 'c1',
      status: 200,
      data: { foo: 'bar' }
    };
    const detB = {
      id: '2',
      timestamp: 't2',
      provider: 'openai',
      model: 'm2',
      connectionId: 'c1',
      status: 200,
      data: {}
    };
    assert.equal(toggleSelectedDetail(null, detA), detA);
    assert.equal(toggleSelectedDetail(detA, detA), null);
    assert.equal(toggleSelectedDetail(detA, detB), detB);
    assert.equal(formatDetailJson(detA), '{\n  "foo": "bar"\n}');
  });

  it('parses settings JSON objects, validates import payloads, and summarizes exports', () => {
    assert.deepEqual(parseSettingsObject('{"theme":"dark"}'), {
      ok: true,
      value: { theme: 'dark' }
    });
    assert.equal(parseSettingsObject('[]').ok, false);
    assert.equal(parseSettingsObject('null').ok, false);
    assert.equal(parseSettingsObject('{bad').ok, false);

    assert.equal(parseImportPayload('{"schemaVersion":1}').ok, true);
    assert.deepEqual(parseImportPayload('{bad'), {
      ok: false,
      error: 'Import payload must be valid JSON.'
    });

    assert.deepEqual(
      buildExportSummary({
        schemaVersion: 2,
        format: 'routrix-db-v2',
        providerConnections: [{}],
        providerNodes: [{}, {}],
        proxyPools: [],
        apiKeys: [{}],
        requestDetails: 'not-an-array'
      }),
      {
        schemaVersion: 2,
        format: 'routrix-db-v2',
        providerConnections: 1,
        providerNodes: 2,
        proxyPools: 0,
        apiKeys: 1,
        requestDetails: 0
      }
    );
  });
});

describe('gateway chat playground pure logic', () => {
  it('collects and deduplicates aliases, combos, and models in deterministic order', () => {
    const options = collectSelectableModels(
      { zed: 'openai/gpt-4o', fast: 'openai/gpt-4o-mini', '': 'ignored' },
      [
        {
          id: 'c1',
          name: 'smart-ui',
          kind: 'fallback',
          models: ['openai/gpt-4o'],
          createdAt: '',
          updatedAt: ''
        },
        {
          id: 'c2',
          name: 'fast',
          kind: 'round-robin',
          models: ['openai/gpt-4o-mini'],
          createdAt: '',
          updatedAt: ''
        }
      ],
      ['openai/gpt-4o-mini', 'fast']
    );
    assert.deepEqual(options, [
      { value: 'fast', label: 'fast -> openai/gpt-4o-mini', kind: 'alias' },
      { value: 'zed', label: 'zed -> openai/gpt-4o', kind: 'alias' },
      { value: 'smart-ui', label: 'smart-ui (combo: fallback)', kind: 'combo' },
      { value: 'openai/gpt-4o-mini', label: 'openai/gpt-4o-mini', kind: 'model' }
    ]);
  });

  it('builds chat completion payloads and rejects blank model or prompt', () => {
    assert.equal(buildChatCompletionRequest('   ', 'hello'), null);
    assert.equal(buildChatCompletionRequest('fast', '   '), null);
    assert.deepEqual(buildChatCompletionRequest(' fast ', ' Hello! '), {
      model: 'fast',
      messages: [{ role: 'user', content: 'Hello!' }],
      stream: false
    });
    assert.deepEqual(buildChatCompletionRequest('fast', 'Hello!', ' Be concise '), {
      model: 'fast',
      messages: [
        { role: 'system', content: 'Be concise' },
        { role: 'user', content: 'Hello!' }
      ],
      stream: false
    });
  });

  it('extracts OpenAI chat responses, usage, error objects, and fallback errors', () => {
    assert.deepEqual(
      extractChatResponse({
        model: 'gpt-4o-mini',
        choices: [{ message: { role: 'assistant', content: 'Hello from provider' } }],
        usage: { prompt_tokens: 12, completion_tokens: 8, total_tokens: 20 }
      }),
      {
        ok: true,
        content: 'Hello from provider',
        model: 'gpt-4o-mini',
        usage: { promptTokens: 12, completionTokens: 8, totalTokens: 20 },
        error: ''
      }
    );

    assert.deepEqual(extractChatResponse({ error: 'no active provider credentials' }), {
      ok: false,
      content: '',
      model: null,
      usage: null,
      error: 'no active provider credentials'
    });

    assert.deepEqual(extractChatResponse({ error: { message: 'upstream rejected' } }), {
      ok: false,
      content: '',
      model: null,
      usage: null,
      error: 'upstream rejected'
    });

    assert.equal(extractChatResponse(null).ok, false);
    assert.equal(extractChatResponse({ choices: [] }).ok, false);
  });

  it('builds multi-turn streaming chat requests and parses incremental SSE delta chunks', () => {
    const req = buildChatCompletionRequest(
      'fast',
      'Next question',
      'System rule',
      [
        { role: 'user', content: 'First' },
        { role: 'assistant', content: 'Answer 1' }
      ],
      true
    );
    assert.deepEqual(req, {
      model: 'fast',
      messages: [
        { role: 'system', content: 'System rule' },
        { role: 'user', content: 'First' },
        { role: 'assistant', content: 'Answer 1' },
        { role: 'user', content: 'Next question' }
      ],
      stream: true
    });

    const firstChunk = parseSseEvents(
      'data: {"model":"gpt-4o-mini","choices":[{"delta":{"content":"Hel"}}]}\r\n\r\ndata: {"cho'
    );
    assert.equal(firstChunk.events.length, 1);
    assert.equal(firstChunk.remainder, 'data: {"cho');
    assert.deepEqual(extractSseDelta(firstChunk.events[0]), {
      contentDelta: 'Hel',
      model: 'gpt-4o-mini',
      usage: null,
      done: false,
      error: null
    });

    const secondChunk = parseSseEvents(
      `${firstChunk.remainder}ices":[{"delta":{"content":"lo"}}],"usage":{"prompt_tokens":4,"completion_tokens":2}}\n\ndata: [DONE]\n\n`
    );
    assert.equal(secondChunk.events.length, 2);
    assert.deepEqual(extractSseDelta(secondChunk.events[0]), {
      contentDelta: 'lo',
      model: null,
      usage: { promptTokens: 4, completionTokens: 2, totalTokens: 6 },
      done: false,
      error: null
    });
    assert.equal(extractSseDelta(secondChunk.events[1]).done, true);
    assert.equal(extractSseDelta('{"error":"upstream failed"}').error, 'upstream failed');
  });
});

describe('pricing pure helpers', () => {
  it('validates pricing draft inputs and marks custom overrides', () => {
    assert.equal(parsePricingDraft('', '1.0', '2.0'), null);
    assert.equal(parsePricingDraft('openai/gpt-4o', '-1', '2.0'), null);
    assert.deepEqual(parsePricingDraft(' openai/gpt-4o ', '2.5', '10'), {
      model: 'openai/gpt-4o',
      input: 2.5,
      output: 10
    });

    const entries = buildPricingEntries(
      { 'openai/gpt-4o': { input: 2.5, output: 10 }, 'custom/m1': { input: 1, output: 2 } },
      { 'custom/m1': { input: 1, output: 2 } }
    );
    assert.deepEqual(entries, [
      { model: 'custom/m1', input: 1, output: 2, overridden: true },
      { model: 'openai/gpt-4o', input: 2.5, output: 10, overridden: false }
    ]);
  });
});

describe('centralized route and endpoint constants', () => {
  it('exposes unique app routes and properly URL-encodes dynamic API paths', () => {
    const appValues = Object.values(APP_ROUTES);
    assert.equal(new Set(appValues).size, appValues.length);
    assert.equal(APP_ROUTES.login, '/dashboard/login');
    assert.equal(APP_ROUTES.chat, '/dashboard/chat');

    assert.equal(API_ROUTES.auth.login, '/api/auth/login');
    assert.equal(API_ROUTES.auth.refresh, '/api/auth/refresh');
    assert.equal(API_ROUTES.dashboardChatCompletions, '/api/dashboard/chat/completions');
    assert.equal(API_ROUTES.providerById('a/b c'), '/api/providers/a%2Fb%20c');
    assert.equal(API_ROUTES.providerNodeById('n/1'), '/api/provider-nodes/n%2F1');
    assert.equal(API_ROUTES.keyById('k?1'), '/api/keys/k%3F1');
    assert.equal(API_ROUTES.comboById('c#1'), '/api/combos/c%231');
    assert.equal(API_ROUTES.proxyPoolById('p 1'), '/api/proxy-pools/p%201');
    assert.equal(API_ROUTES.proxyPoolTestById('p/1'), '/api/proxy-pools/p%2F1/test');
    assert.equal(API_ROUTES.pricing, '/api/pricing');
    assert.equal(API_ROUTES.pricingByModel('openai/gpt-4o'), '/api/pricing?model=openai%2Fgpt-4o');
    assert.equal(API_ROUTES.modelAliasByName('fast/v1'), '/api/models/alias/fast%2Fv1');
    assert.equal(AUTH_HEADERS.csrfToken, 'x-csrf-token');
  });
});

describe('9router legacy db.json detection and preview summary', () => {
  it('detects routrix-v1 vs legacy-9router vs invalid formats accurately', () => {
    assert.equal(
      detectImportBundleFormat({ format: 'routrix-encrypted-export-v1', schemaVersion: 2 }),
      'routrix-v1'
    );
    assert.equal(
      detectImportBundleFormat({ format: 'routrix-encrypted-export-v1', schemaVersion: 99 }),
      'unknown'
    );
    assert.equal(
      detectImportBundleFormat({ providerConnections: [], combos: [], modelAliases: {} }),
      'legacy-9router'
    );
    assert.equal(detectImportBundleFormat({ foo: 'bar' }), 'unknown');

    const preview = summarizeImportCandidate(
      JSON.stringify({
        providerConnections: [{ id: 'c1' }],
        providerNodes: [{ id: 'n1' }, { id: 'n2' }],
        apiKeys: [{ id: 'k1' }],
        combos: [{ id: 'cb1' }],
        customModels: [{ id: 'm1' }, { id: 'm2' }, { id: 'm3' }]
      })
    );
    assert.equal(preview.valid, true);
    assert.equal(preview.format, 'legacy-9router');
    assert.deepEqual(preview.counts, {
      connections: 1,
      nodes: 2,
      proxyPools: 0,
      keys: 1,
      combos: 1,
      customModels: 3
    });

    const invalid = summarizeImportCandidate('{"foo":"bar"}');
    assert.equal(invalid.valid, false);
    assert.equal(invalid.format, 'unknown');
  });
});

describe('session-verified 401 redirect guards', () => {
  it('sendGatewayChatAction avoids redirect loop when local session is still active', async () => {
    const redirects: string[] = [];
    const payload = {
      model: 'smart',
      messages: [{ role: 'user' as const, content: 'hello' }],
      stream: false
    };

    const activeOutcome = await sendGatewayChatAction(payload, undefined, {
      mutate: async () => ({
        kind: 'response',
        response: new Response(JSON.stringify({ error: 'upstream provider rejected credentials' }), {
          status: 401,
          headers: { 'content-type': 'application/json' }
        })
      }),
      checkSession: async () => 'authenticated',
      redirect: (url) => redirects.push(url)
    });
    assert.deepEqual(redirects, []);
    assert.deepEqual(activeOutcome, {
      kind: 'error',
      status: 401,
      error: 'upstream provider rejected credentials'
    });

    const expiredOutcome = await sendGatewayChatAction(payload, undefined, {
      mutate: async () => ({
        kind: 'response',
        response: new Response(JSON.stringify({ error: 'unauthorized' }), { status: 401 })
      }),
      checkSession: async () => 'denied',
      redirect: (url) => redirects.push(url)
    });
    assert.deepEqual(redirects, [APP_ROUTES.login]);
    assert.deepEqual(expiredOutcome, { kind: 'signed-out' });
  });

  it('submitChat and apiRequest redirect only when local session is denied', async () => {
    const redirects: string[] = [];
    const activeSubmit = await submitChat({
      mutate: async () => ({
        kind: 'response',
        response: new Response(null, { status: 401 })
      }),
      checkSession: async () => 'authenticated',
      redirect: (url) => redirects.push(url)
    });
    assert.equal(activeSubmit, 'chat-unavailable');
    assert.deepEqual(redirects, []);

    const expiredSubmit = await submitChat({
      mutate: async () => ({ kind: 'denied' }),
      checkSession: async () => 'denied',
      redirect: (url) => redirects.push(url)
    });
    assert.equal(expiredSubmit, 'signed-out');
    assert.deepEqual(redirects, [APP_ROUTES.login]);

    const origFetch = globalThis.fetch;
    try {
      globalThis.fetch = (async () =>
        new Response(JSON.stringify({ error: 'upstream auth rejected' }), {
          status: 401,
          headers: { 'content-type': 'application/json' }
        })) as typeof fetch;

      const apiActive = await apiRequest('/api/providers', {
        checkSession: async () => 'authenticated',
        redirect: (url) => redirects.push(url)
      });
      assert.deepEqual(apiActive, {
        ok: false,
        status: 401,
        error: 'upstream auth rejected'
      });
      assert.equal(redirects.length, 1);

      const apiExpired = await apiRequest('/api/providers', {
        checkSession: async () => 'denied',
        redirect: (url) => redirects.push(url)
      });
      assert.deepEqual(apiExpired, {
        ok: false,
        status: 401,
        error: 'Session expired. Please sign in again.'
      });
      assert.deepEqual(redirects, [APP_ROUTES.login, APP_ROUTES.login]);
    } finally {
      globalThis.fetch = origFetch;
    }
  });

  it('getSession and authenticatedMutation deduplicate refresh and retry once on 401', async () => {
    const origFetch = globalThis.fetch;
    try {
      let sessionCalls = 0;
      let refreshCalls = 0;
      let csrfCalls = 0;
      let mutationCalls = 0;

      globalThis.fetch = (async (input: RequestInfo | URL) => {
        const url = typeof input === 'string' ? input : input.toString();
        if (url === API_ROUTES.auth.session) {
          sessionCalls += 1;
          return new Response(null, { status: 401 });
        }
        if (url === API_ROUTES.auth.refresh) {
          refreshCalls += 1;
          await new Promise((resolve) => setTimeout(resolve, 10));
          return new Response(JSON.stringify({ authenticated: true }), { status: 200 });
        }
        if (url === API_ROUTES.auth.csrf) {
          csrfCalls += 1;
          if (csrfCalls === 1) {
            return new Response(null, { status: 401 });
          }
          return new Response(JSON.stringify({ csrfToken: 'fresh-csrf' }), { status: 200 });
        }
        if (url === '/api/providers') {
          mutationCalls += 1;
          return new Response(JSON.stringify({ ok: true }), { status: 200 });
        }
        return new Response(null, { status: 404 });
      }) as typeof fetch;

      const concurrentRefreshes = await Promise.all([
        refreshSession(),
        refreshSession(),
        refreshSession()
      ]);
      assert.deepEqual(concurrentRefreshes, ['authenticated', 'authenticated', 'authenticated']);
      assert.equal(refreshCalls, 1);

      const sessionOutcome = await getSession();
      assert.equal(sessionOutcome, 'authenticated');
      assert.equal(sessionCalls, 1);
      assert.equal(refreshCalls, 2);

      const mutationOutcome = await authenticatedMutation('/api/providers', 'POST', { name: 'test' });
      assert.equal(mutationOutcome.kind, 'response');
      assert.equal(mutationOutcome.response.status, 200);
      assert.equal(csrfCalls, 2);
      assert.equal(refreshCalls, 3);
      assert.equal(mutationCalls, 1);
    } finally {
      globalThis.fetch = origFetch;
    }
  });
});
