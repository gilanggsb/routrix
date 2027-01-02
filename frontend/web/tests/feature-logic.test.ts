import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  buildMonitoringRetentionPatch,
  extractMonitoringRetentionValues,
  formatMonitoringBytes,
  formatMonitoringStorageStatus,
  needsOffConfirmation,
  type MonitoringRetentionValues
} from '../src/features/settings/logic/monitoring-retention-pure.ts';
import { clientBaseUrl, configurationChecklist, copyApiPath, overviewCost, topModels } from '../src/features/dashboard/logic/overview-pure.ts';

it('keeps ambiguous pricing unknown and ranks truncated models by requests', () => {
  assert.equal(overviewCost(0, 2), '—');
  assert.equal(overviewCost(0, 0), '$0.0000');
  assert.equal(overviewCost(0.5, 2), '$0.5000');
  const items = [{ label: 'b', requests: 2 }, { label: 'a', requests: 8 }];
  assert.deepEqual(topModels(items), [items[1], items[0]]);
  assert.deepEqual(topModels([]), []);
});

import { providerOverview, displayProvider, displayRequestModel, recentOverviewRequests, validateLiveSnapshot } from '../src/features/dashboard/logic/overview-live.ts';

it('summarizes enabled connections and limits snapshot activity without inventing model routes', () => {
  assert.deepEqual(providerOverview([{ provider: 'a', isActive: true }, { provider: 'a', isActive: false }, { provider: 'b', isActive: false }]), [
    { provider: 'a', enabled: 1, total: 2 }, { provider: 'b', enabled: 0, total: 1 }
  ]);
  assert.equal(displayRequestModel('alias', 'model'), 'alias → model');
  assert.equal(displayRequestModel('model', 'model'), 'model');
  assert.equal(displayRequestModel('alias', null), 'alias');
  assert.equal(displayRequestModel(null, null), 'Unknown model');
  assert.equal(displayRequestModel('alias', 'raw-id', [{ model: 'raw-id', requestedModel: 'alias' }]), 'alias → raw-id');
  assert.equal(displayProvider('ALPHA', { alpha: 'Alpha Connection' }), 'Alpha Connection');
  assert.equal(displayProvider('unknown', { alpha: 'Alpha Connection' }), 'unknown');
  assert.equal(displayProvider('alpha', { ALPHA: 42, alpha: '  ' }), 'alpha');
  assert.equal(displayProvider(null), 'Unknown provider');
  const entries = Array.from({ length: 7 }, (_, i) => ({ timestamp: String(i), provider: null, model: 'm', status: 200, promptTokens: 0, completionTokens: 0, cachedTokens: 0 }));
  assert.deepEqual(recentOverviewRequests(entries), entries.slice(0, 5));
});

it('validates every required stream field without rejecting nullable server fields', () => {
  const active = { provider: '', model: '', requestedModel: null, startedAt: 0 };
  const recent = { timestamp: '', provider: null, model: null, requestedModel: null, promptTokens: 0, completionTokens: 0, cachedTokens: 0, status: 0 };
  const valid = { activeRequests: [active], recentRequests: [recent], lastProvider: null, errorProvider: null };
  assert.equal(validateLiveSnapshot(valid), true);
  for (const key of Object.keys(active)) assert.equal(validateLiveSnapshot({ ...valid, activeRequests: [{ ...active, [key]: undefined }] }), false, key);
  for (const key of Object.keys(recent)) assert.equal(validateLiveSnapshot({ ...valid, recentRequests: [{ ...recent, [key]: undefined }] }), false, key);
  for (const key of Object.keys(valid)) assert.equal(validateLiveSnapshot({ ...valid, [key]: undefined }), false, key);
  assert.equal(validateLiveSnapshot({ ...valid, recentRequests: [{ ...recent, status: NaN }] }), false);
  assert.equal(validateLiveSnapshot({ ...valid, activeRequests: [{ ...active, startedAt: Infinity }] }), false);
});

describe('dashboard overview', () => {

  it('shows configuration checklist only with known incomplete counts', () => {
    assert.deepEqual(configurationChecklist(0, 0), { providers: true, keys: true });
    assert.deepEqual(configurationChecklist(1, 0), { providers: false, keys: true });
    assert.equal(configurationChecklist(1, 1), null);
    assert.equal(configurationChecklist(null, 0), null);
    assert.equal(configurationChecklist(0, null), null);
  });

  it('reports clipboard failure instead of pretending success', async () => {
    assert.equal(await copyApiPath('/v1', { writeText: async () => {} }), true);
    assert.equal(await copyApiPath('/v1', { writeText: async () => { throw new Error('denied'); } }), false);
    assert.equal(await copyApiPath('/v1', undefined), false);
  });

  it('derives Base URL only from pure http/https origins and falls back to /v1', () => {
    assert.deepEqual(clientBaseUrl('https://routrix.example.com'), { label: 'Base URL', value: 'https://routrix.example.com/v1' });
    assert.deepEqual(clientBaseUrl('http://127.0.0.1:20127/'), { label: 'Base URL', value: 'http://127.0.0.1:20127/v1' });
    for (const invalid of [null, undefined, '', 'not-a-url', 'ftp://routrix.example.com', 'https://routrix.example.com/api', 'https://user:pass@routrix.example.com', 'https://routrix.example.com?x=1', 'https://routrix.example.com#hash']) {
      assert.deepEqual(clientBaseUrl(invalid), { label: 'API Path', value: '/v1' }, String(invalid));
    }
  });
});

import { dailyBarWidths, dailyUsage, formatEstimatedUsd } from '../src/features/usage/logic/daily-usage.ts';
import { buildTopologyLayout, deduplicateTopologyProviders, formatRelativeAge, normalizeLiveSnapshot } from '../src/features/usage/logic/topology.ts';
import { clampUsagePage } from '../src/features/usage/logic/usage.ts';
import { buildUsageDetailsQuery, buildUsageQuery, usageBreakdownRoute, usageDetailsRoute, usageHistoryRoute, usageStatsRoute } from '../src/features/usage/services/usage-api.ts';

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
  getProviderIconSrc,
  markProviderIconMissing,
  resetMissingProviderIcons,
  resolveProviderIconId
} from '../src/features/providers/logic/provider-icon.ts';
import {
  BUILTIN_PROVIDER_DEFS,
  appendModelsPathIfEligible,
  buildConnectionPayload,
  buildDraftConnectionValidationPayload,
  buildNodePayload,
  buildProviderCatalog,
  computeReorderedConnectionPriorities,
  connectionDraftFromModel,
  extractProviderModelRows,
  filterProviderCards,
  findNewImportedModelIds,
  formatProviderEntityName,
  generateUniqueEntityId,
  nodeDraftFromModel,
  normalizeProviderModelIds,
  parseFetchedModelIds,
  resolveBaseUrlForProviderChange,
  resolveProviderModelPrefix,
  summarizeProviderStats,
  connectionMeta,
  connectionStatus,
  providerHostLabel,
  providerProblem,
  providerHealth
} from '../src/features/providers/logic/providers-pure.ts';
import {
  buildApiKeyPayload,
  buildKeyAccessCatalog,
  filterKeyAccessGroups,
  generatePlaintextApiKey,
  generateUniqueKeyId,
  keyDraftFromMeta,
  matchesKeyAccessSearch,
  parseAllowList,
  serializeAllowList,
  toggleAllowEntry
} from '../src/features/keys/logic/keys-pure.ts';
import {
  MAX_SAFE_LIMIT,
  buildLimitsPayload,
  formatKeyLimitSummary,
  limitsDraftFromMeta
} from '../src/features/keys/logic/limits-pure.ts';
import {
  aliasEntriesFromRecord,
  buildComboPayload,
  comboDraftFromModel,
  filterAliases,
  filterCombos,
  formatComboModels,
  moveComboModel,
  parseComboModels,
  validateAliasDraft,
  validateComboName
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
  buildAreaChartGeometry,
  formatMetricAxisValue
} from '../src/features/usage/logic/daily-usage.ts';
import {
  allocateCosts,
  groupModelBreakdownRows
} from '../src/features/usage/logic/breakdown.ts';
import {
  buildUtcCalendarDays,
  formatUtcDateKey,
  initialCalendarMonth,
  isDateInRange,
  nextRangeSelection,
  parseUtcDateKey,
  shiftUtcMonth
} from '../src/features/usage/logic/calendar.ts';
import {
  formatUserDate,
  formatUserDateTime,
  formatUserTimeZoneLabel
} from '../src/lib/datetime.ts';
import { extractRequestDetailBlocks } from '../src/features/usage/logic/detail-blocks.ts';
import {
  buildExportSummary,
  buildPricingSyncPatch,
  buildSettingsPatch,
  DEFAULT_PRICING_SYNC_VALUES,
  detectImportBundleFormat,
  extractPricingSyncValues,
  isValidBackupPassphrase,
  isValidPricingSyncInterval,
  extractSettingsFormValues,
  parseImportPayload,
  parseSettingsObject,
  summarizeImportCandidate,
  validateBackupExportInput
} from '../src/features/settings/logic/settings-pure.ts';
import { exportDatabaseAction } from '../src/features/settings/logic/settings.ts';
import {
  buildChatCompletionRequest,
  collectPlaygroundModelOptions,
  collectSelectableModels,
  extractChatResponse,
  extractSseDelta,
  filterSelectableModels,
  parseSseEvents,
  selectableModelCategory
} from '../src/features/dashboard/logic/chat-pure.ts';
import { API_ROUTES, APP_ROUTES, AUTH_HEADERS } from '../src/lib/routes.ts';
import { apiRequest } from '../src/lib/api-client.ts';
import {
  authenticatedMutation,
  changePassword,
  fetchDefaultPassword,
  getSession,
  onPasswordChangeRequired,
  refreshSession
} from '../src/features/auth/services/auth-api.ts';
import { requireSession, submitChat } from '../src/features/auth/logic/session.ts';
import { submitPasswordChange, validatePasswordChange } from '../src/features/auth/logic/password.ts';
import { sendGatewayChatAction } from '../src/features/dashboard/logic/chat.ts';
import {
  deleteNodeAction,
  saveConnectionAction,
  saveNodeAction
} from '../src/features/providers/logic/providers.ts';

describe('monitoring retention helpers', () => {
  it('uses safe defaults and builds the non-secret patch', () => {
    assert.deepEqual(extractMonitoringRetentionValues({}), { flushMinutes: 5, retentionHours: 24 });
    const values: MonitoringRetentionValues = { flushMinutes: 0, retentionHours: 168 };
    assert.deepEqual(buildMonitoringRetentionPatch(values), {
      monitoringFlushIntervalMinutes: 0,
      monitoringRecentRetentionHours: 168
    });
  });

  it('formats all storage states including errors without hiding zero values', () => {
    assert.equal(formatMonitoringStorageStatus('off'), 'Off');
    assert.equal(formatMonitoringStorageStatus('empty'), 'Empty');
    assert.equal(formatMonitoringStorageStatus('saved'), 'Saved');
    assert.equal(formatMonitoringStorageStatus('error'), 'Error');
    assert.equal(formatMonitoringStorageStatus('unavailable'), 'Unavailable');
    assert.equal(formatMonitoringStorageStatus('unexpected'), 'Unknown');
    assert.equal(formatMonitoringBytes(0), '0 B');
    assert.equal(formatMonitoringBytes(1536), '1.5 KB');
    assert.equal(formatMonitoringBytes(1_048_576), '1.00 MB');
    assert.equal(formatMonitoringBytes(null), 'Unavailable');
    assert.equal(needsOffConfirmation(5, 0), true);
    assert.equal(needsOffConfirmation(0, 0), false);
    assert.equal(needsOffConfirmation(5, 15), false);
  });
});

describe('settings advanced JSON precedence', () => {
  it('keeps structured card values authoritative over Advanced JSON duplicates', () => {
    const patch = buildSettingsPatch(
      {
        fallbackStrategy: 'round-robin',
        upstreamHandshakeTimeoutSecs: 60,
        upstreamIdleTimeoutSecs: 120
      },
      JSON.stringify({ fallbackStrategy: 'fallback', monitoringFlushIntervalMinutes: 1 })
    );
    assert.equal(patch.ok, true);
    if (patch.ok) {
      assert.equal(patch.value.fallbackStrategy, 'round-robin');
      assert.equal(patch.value.monitoringFlushIntervalMinutes, 1);
    }
  });
});

describe('dashboard action runner and shell logic', () => {
  it('formats 400 errors with prefix and keeps other status errors as-is', () => {
    assert.equal(formatActionError({ status: 400, error: 'Bad URL' }), 'Request rejected (400): Bad URL');
    assert.equal(formatActionError({ status: 500, error: 'Internal failure' }), 'Internal failure');
  });

  it('runApiAction manages pending keys, notice, errorMsg, and onSuccess across outcomes', async () => {
    const ui = createActionState();
    ui.errorMsg = 'stale error';
    let reloaded = false;

    const okResult = await runApiAction(
      ui,
      'test:action',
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
    assert.deepEqual(ui.pending, []);
    assert.equal(ui.errorMsg, '');
    assert.equal(ui.notice, 'Saved conn-1');

    let calledOnFailure = false;
    const failResult = await runApiAction(
      ui,
      'test:action',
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
    assert.deepEqual(ui.pending, []);
    assert.equal(ui.notice, '');
    assert.equal(ui.errorMsg, 'Request rejected (400): SSRF blocked');
  });

  it('exposes all dashboard nav items and maps health status copy & 204 probe', async () => {
    assert.equal(DASHBOARD_NAV_ITEMS.length, 12);
    assert.equal(new Set(DASHBOARD_NAV_ITEMS.map((i) => i.href)).size, 12);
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

  it('auto-generates unique IDs and builds draft validation payloads', () => {
    const connA = connectionDraftFromModel(null);
    const connB = connectionDraftFromModel(null);
    assert.ok(/^conn-[a-z0-9-]+$/i.test(connA.id));
    assert.ok(connA.id !== connB.id);

    const oaiNode = nodeDraftFromModel(null, 'openai-compatible');
    const antNode = nodeDraftFromModel(null, 'anthropic-compatible');
    assert.ok(/^openai-compatible-chat-[a-z0-9-]+$/i.test(oaiNode.id));
    assert.ok(/^anthropic-compatible-[a-z0-9-]+$/i.test(antNode.id));
    assert.ok(/^custom-[a-z0-9-]+$/i.test(generateUniqueEntityId('custom')));

    assert.deepEqual(
      buildDraftConnectionValidationPayload(null, { baseUrl: ' https://api.openai.com/v1 ' }, ' sk-1 '),
      { baseUrl: 'https://api.openai.com/v1', apiKey: 'sk-1' }
    );

    const existingConn = {
      id: 'conn-existing',
      provider: 'openai',
      authType: 'apikey',
      name: 'Existing',
      email: null,
      priority: 1,
      isActive: true,
      data: { baseUrl: 'https://api.openai.com/v1' },
      createdAt: '',
      updatedAt: ''
    };
    assert.deepEqual(
      buildDraftConnectionValidationPayload(existingConn, { baseUrl: 'https://api.openai.com/v1' }, ''),
      { connectionId: 'conn-existing' }
    );
    assert.deepEqual(
      buildDraftConnectionValidationPayload(existingConn, { baseUrl: 'https://api.openai.com/v1' }, ' sk-new '),
      { baseUrl: 'https://api.openai.com/v1', apiKey: 'sk-new' }
    );

    assert.equal(
      appendModelsPathIfEligible('https://weizerouter.web.id/v1/'),
      'https://weizerouter.web.id/v1/models'
    );
    assert.equal(appendModelsPathIfEligible('https://weizerouter.web.id/v1/models'), null);
    assert.equal(formatProviderEntityName('conn-123', 'premkey'), 'premkey');
    assert.equal(formatProviderEntityName('conn-123', '   '), 'conn-123');
    assert.equal(formatProviderEntityName('conn-123', null), 'conn-123');

    const conn1 = { ...existingConn, id: 'c1', priority: 1 };
    const conn2 = { ...existingConn, id: 'c2', priority: 2 };
    const conn3 = { ...existingConn, id: 'c3', priority: 3 };
    const reordered = computeReorderedConnectionPriorities([conn1, conn2, conn3], 'c2', 'up');
    assert.deepEqual(
      reordered.map((u) => ({ id: u.connection.id, priority: u.priority })),
      [
        { id: 'c2', priority: 1 },
        { id: 'c1', priority: 2 }
      ]
    );
    assert.deepEqual(computeReorderedConnectionPriorities([conn1, conn2], 'c1', 'up'), []);
  });

  it('builds provider node draft and trimmed payload', () => {
    const draft = nodeDraftFromModel(null);
    const payload = buildNodePayload({
      ...draft,
      id: ' n1 ',
      type: ' openai-compatible ',
      name: ' Local Node ',
      prefix: ' weize ',
      baseUrl: ' https://api.openai.com/v1 ',
      proxyUrl: ''
    });
    assert.deepEqual(payload, {
      id: 'n1',
      type: 'openai-compatible',
      name: 'Local Node',
      data: { baseUrl: 'https://api.openai.com/v1', prefix: 'weize' }
    });
  });

  it('resolves provider prefixes, extracts model rows, and deduplicates /models imports', () => {
    const customCard = { id: 'openai-compatible-chat-5963', prefix: 'weize' };
    assert.equal(resolveProviderModelPrefix(customCard), 'weize');
    assert.deepEqual(normalizeProviderModelIds('weize', 'gpt-4o'), {
      modelId: 'gpt-4o',
      fullModel: 'weize/gpt-4o'
    });
    assert.deepEqual(normalizeProviderModelIds('weize', 'weize/wz/gpt-6-luna'), {
      modelId: 'wz/gpt-6-luna',
      fullModel: 'weize/wz/gpt-6-luna'
    });

    const rows = extractProviderModelRows(
      customCard,
      {
        'weize/wz/gpt-6-luna': 'weize/wz/gpt-6-luna',
        quick: 'weize/wz/deepseek-v4.1-flash',
        other: 'openai/gpt-4o'
      },
      ['weize/wz/gpt-6-luna', 'openai-compatible-chat-5963/legacy-m1', 'unrelated-combo']
    );
    assert.deepEqual(
      rows.map((r) => ({ id: r.id, fullModel: r.fullModel, aliasBadge: r.aliasBadge, source: r.source })),
      [
        { id: 'legacy-m1', fullModel: 'openai-compatible-chat-5963/legacy-m1', aliasBadge: null, source: 'custom' },
        { id: 'wz/deepseek-v4.1-flash', fullModel: 'weize/wz/deepseek-v4.1-flash', aliasBadge: 'quick', source: 'alias' },
        { id: 'wz/gpt-6-luna', fullModel: 'weize/wz/gpt-6-luna', aliasBadge: null, source: 'alias' }
      ]
    );

    const parsed = parseFetchedModelIds({
      data: [{ id: 'wz/gpt-6-luna' }, { id: 'gpt-4o' }, { name: 'gpt-4o' }, { model: 'claude-3-7' }]
    });
    assert.deepEqual(parsed, ['wz/gpt-6-luna', 'gpt-4o', 'claude-3-7']);

    assert.deepEqual(findNewImportedModelIds(rows, parsed, 'weize'), [
      { modelId: 'gpt-4o', fullModel: 'weize/gpt-4o' },
      { modelId: 'claude-3-7', fullModel: 'weize/claude-3-7' }
    ]);
    assert.equal(API_ROUTES.providerModelsById('a/b'), '/api/providers/a%2Fb/models');
  });

  it('builds provider catalog cards, stats, and search/status filters accurately', () => {
    const nodes = [
      {
        id: 'openai-compatible-chat-5963',
        type: 'openai-compatible',
        name: 'Weize Router',
        data: { baseUrl: 'https://weizerouter.web.id/v1', apiType: 'chat' },
        createdAt: '',
        updatedAt: ''
      }
    ];
    const connections = [
      {
        id: 'c-oa-1',
        provider: 'openai',
        authType: 'apikey',
        name: 'OpenAI Primary',
        email: null,
        priority: 2,
        isActive: true,
        data: { baseUrl: 'https://api.openai.com/v1' },
        createdAt: '',
        updatedAt: ''
      },
      {
        id: 'c-oa-2',
        provider: 'openai',
        authType: 'apikey',
        name: 'OpenAI Backup',
        email: null,
        priority: 1,
        isActive: false,
        data: { baseUrl: 'https://api.openai.com/v1' },
        createdAt: '',
        updatedAt: ''
      },
      {
        id: 'c-custom-1',
        provider: 'openai-compatible-chat-5963',
        authType: 'apikey',
        name: 'premkey',
        email: null,
        priority: 1,
        isActive: true,
        data: { baseUrl: 'https://weizerouter.web.id/v1' },
        createdAt: '',
        updatedAt: ''
      },
      {
        id: 'c-orphan-1',
        provider: 'custom-legacy',
        authType: 'apikey',
        name: 'Orphan Conn',
        email: null,
        priority: 1,
        isActive: false,
        data: { baseUrl: 'https://legacy.example.com/v1' },
        createdAt: '',
        updatedAt: ''
      }
    ];

    const catalog = buildProviderCatalog(connections, nodes);
    assert.equal(catalog.customCards.length, 1);
    assert.equal(catalog.customCards[0].id, 'openai-compatible-chat-5963');
    assert.equal(catalog.customCards[0].badgeLabel, 'Chat');
    assert.equal(catalog.customCards[0].stats.connectedCount, 1);

    const openaiCard = catalog.builtinCards.find((card) => card.id === 'openai');
    assert.ok(openaiCard);
    assert.deepEqual(openaiCard.connections.map((c) => c.id), ['c-oa-2', 'c-oa-1']);
    assert.deepEqual(summarizeProviderStats(openaiCard.connections), {
      connectedCount: 1,
      disabledCount: 1,
      totalCount: 2,
      allDisabled: false
    });

    const orphanCard = catalog.builtinCards.find((card) => card.id === 'custom-legacy');
    assert.ok(orphanCard);
    assert.equal(orphanCard.stats.allDisabled, true);

    assert.equal(filterProviderCards(catalog.builtinCards, 'premkey', 'all').length, 0);
    assert.equal(filterProviderCards(catalog.customCards, 'premkey', 'connected').length, 1);
    assert.equal(filterProviderCards(catalog.builtinCards, '', 'disabled').map((c) => c.id).join(','), 'custom-legacy');
    assert.equal(filterProviderCards(catalog.builtinCards, 'claude', 'empty').length, 1);
  });

  it('exposes expanded built-in providers grouped into freeTierCards and apiKeyCards with connected-first sorting', () => {
    const ids = BUILTIN_PROVIDER_DEFS.map((d) => d.id);
    assert.ok(ids.length >= 28);
    assert.equal(new Set(ids).size, ids.length, 'provider IDs must be unique');
    assert.ok(ids.includes('openrouter'));
    assert.ok(ids.includes('deepseek'));
    assert.ok(ids.includes('gemini'));
    assert.ok(ids.includes('groq'));

    const catalog = buildProviderCatalog(
      [
        {
          id: 'c-ds-1',
          provider: 'deepseek',
          authType: 'apikey',
          name: 'DS Main',
          email: null,
          priority: 1,
          isActive: true,
          data: { baseUrl: 'https://api.deepseek.com' },
          createdAt: '',
          updatedAt: ''
        },
        {
          id: 'c-gq-1',
          provider: 'groq',
          authType: 'apikey',
          name: 'Groq Free',
          email: null,
          priority: 1,
          isActive: true,
          data: { baseUrl: 'https://api.groq.com/openai/v1' },
          createdAt: '',
          updatedAt: ''
        }
      ],
      []
    );

    assert.ok(catalog.freeTierCards.length >= 8);
    assert.ok(catalog.apiKeyCards.length >= 20);
    assert.equal(catalog.freeTierCards[0].id, 'groq', 'connected free-tier provider sorts first');
    assert.equal(catalog.apiKeyCards[0].id, 'deepseek', 'connected api-key provider sorts first');
    assert.equal(catalog.freeTierCards.find((c) => c.id === 'openrouter')?.iconId, 'openrouter');
  });

  it('auto-syncs baseUrl when switching provider unless user entered a custom URL', () => {
    assert.equal(
      resolveBaseUrlForProviderChange('openai', 'deepseek', 'https://api.openai.com/v1'),
      'https://api.deepseek.com'
    );
    assert.equal(
      resolveBaseUrlForProviderChange('openai', 'openrouter', ''),
      'https://openrouter.ai/api/v1'
    );
    assert.equal(
      resolveBaseUrlForProviderChange('openai', 'deepseek', 'https://my-custom-proxy.example.com/v1'),
      'https://my-custom-proxy.example.com/v1'
    );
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

  it('generates keys, parses/toggles allow lists, and filters access picker groups', () => {
    assert.ok(/^key-[a-z0-9-]+$/i.test(generateUniqueKeyId()));
    assert.ok(/^sk-[0-9a-f]{12}-[0-9a-f]{12}-[0-9a-f]{12}$/i.test(generatePlaintextApiKey()));

    assert.deepEqual(parseAllowList('openai/*, fast , openai/*'), ['openai/*', 'fast']);
    assert.deepEqual(parseAllowList('["claude/*", "Fast"]'), ['claude/*', 'Fast']);
    assert.equal(serializeAllowList([' openai/* ', 'fast', 'OPENAI/*']), 'openai/*,fast');
    assert.equal(serializeAllowList([]), null);

    assert.deepEqual(toggleAllowEntry(['Fast', 'openai/gpt-4o'], 'fast'), ['openai/gpt-4o']);
    assert.deepEqual(toggleAllowEntry(['Fast'], 'claude/sonnet'), ['Fast', 'claude/sonnet']);

    assert.equal(matchesKeyAccessSearch('anthropic/claude-opus-4', 'claude -haiku'), true);
    assert.equal(matchesKeyAccessSearch('anthropic/claude-haiku-4', 'claude -haiku'), false);
    assert.equal(matchesKeyAccessSearch('openai/text-embedding-3', '!embed'), false);
    assert.equal(matchesKeyAccessSearch('weize/wz/gpt-6-luna', '/gpt-\\d+/'), true);

    const groups = buildKeyAccessCatalog({
      combos: [{ id: 'c1', name: 'Fast', kind: 'fallback', models: ['openai/gpt-4o'], createdAt: '', updatedAt: '' }],
      aliases: { 'weize/wz/gpt-6-luna': 'weize/wz/gpt-6-luna', quick: 'Fast' },
      models: ['Fast', 'openai/gpt-4o', 'weize/wz/gpt-6-luna'],
      connections: [],
      nodes: [
        {
          id: 'n-weize',
          type: 'openai-compatible',
          name: 'Weize Router',
          data: { baseUrl: 'https://weizerouter.web.id/v1', prefix: 'weize' },
          createdAt: '',
          updatedAt: ''
        }
      ]
    });

    assert.equal(groups[0].label, 'Combos');
    assert.deepEqual(groups[0].items, ['Fast']);
    const weizeGroup = groups.find((g) => g.label === 'Weize Router');
    assert.ok(weizeGroup);
    assert.deepEqual(weizeGroup.items, ['weize/wz/gpt-6-luna']);

    const filtered = filterKeyAccessGroups(groups, '/luna/');
    assert.deepEqual(filtered.visibleItems, ['weize/wz/gpt-6-luna']);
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

    assert.equal(validateComboName('my-combo_1.0'), '');
    assert.ok(validateComboName('bad combo!').length > 0);
    assert.ok(/^combo-[a-z0-9-]+$/i.test(comboDraftFromModel(null).id));
    assert.deepEqual(moveComboModel(['m1', 'm2', 'm3'], 2, 0), ['m3', 'm1', 'm2']);
    assert.deepEqual(moveComboModel(['m1', 'm2'], 0, 5), ['m1', 'm2']);

    const comboItems = [
      { id: 'c1', name: 'Fast', kind: 'fallback', models: ['weize/wz/gpt-6-luna'], createdAt: '', updatedAt: '' },
      { id: 'c2', name: 'Code', kind: 'round-robin', models: ['openai/gpt-4o'], createdAt: '', updatedAt: '' }
    ];
    assert.deepEqual(filterCombos(comboItems, 'gpt-6').map((c) => c.name), ['Fast']);
    assert.deepEqual(filterCombos(comboItems, 'code').map((c) => c.name), ['Code']);

    const aliasEntries = aliasEntriesFromRecord({
      'gpt-5-luna': 'weize/wz/gpt-6-luna',
      'alpha': 'openai/gpt-4o',
      'Self': 'self'
    });
    assert.deepEqual(aliasEntries, [
      { alias: 'alpha', target: 'openai/gpt-4o' },
      { alias: 'gpt-5-luna', target: 'weize/wz/gpt-6-luna' }
    ]);
    assert.deepEqual(filterAliases(aliasEntries, 'luna').map((a) => a.alias), ['gpt-5-luna']);
    assert.deepEqual(filterAliases(aliasEntries, 'gpt-4o').map((a) => a.alias), ['alpha']);
    assert.equal(validateAliasDraft('', 'openai/gpt-4o') !== '', true);
    assert.equal(validateAliasDraft('fast', '') !== '', true);
    assert.equal(validateAliasDraft('fast', 'fast') !== '', true);
    assert.equal(validateAliasDraft('fast', 'openai/gpt-4o'), '');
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

    assert.deepEqual(extractSettingsFormValues({ fallbackStrategy: 'round-robin' }), {
      fallbackStrategy: 'round-robin',
      upstreamHandshakeTimeoutSecs: 60,
      upstreamIdleTimeoutSecs: 120
    });
    assert.deepEqual(extractSettingsFormValues({}), {
      fallbackStrategy: 'fallback',
      upstreamHandshakeTimeoutSecs: 60,
      upstreamIdleTimeoutSecs: 120
    });
    assert.deepEqual(
      buildSettingsPatch(
        {
          fallbackStrategy: 'round-robin',
          upstreamHandshakeTimeoutSecs: 120,
          upstreamIdleTimeoutSecs: 300
        },
        '{"custom":true}'
      ),
      {
        ok: true,
        value: {
          custom: true,
          fallbackStrategy: 'round-robin',
          upstreamHandshakeTimeoutSecs: 120,
          upstreamIdleTimeoutSecs: 300
        }
      }
    );
    assert.equal(
      buildSettingsPatch(
        {
          fallbackStrategy: 'fallback',
          upstreamHandshakeTimeoutSecs: 60,
          upstreamIdleTimeoutSecs: 120
        },
        '{invalid'
      ).ok,
      false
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
    assert.equal(selectableModelCategory(options[0]), 'Alias');
    assert.equal(selectableModelCategory(options[2]), 'Combo');
    assert.equal(selectableModelCategory(options[3]), 'openai');
    assert.deepEqual(
      filterSelectableModels(options, 'openai').map((o) => o.value),
      ['fast', 'zed', 'openai/gpt-4o-mini']
    );
    assert.deepEqual(
      filterSelectableModels(options, 'combo').map((o) => o.value),
      ['smart-ui']
    );

    const playgroundOpts = collectPlaygroundModelOptions({
      aliases: {
        quick: 'Fast',
        'weize/wz/deepseek-v4-pro': 'weize/wz/deepseek-v4-pro'
      },
      combos: [
        {
          id: 'c1',
          name: 'Fast',
          kind: 'fallback',
          models: ['weize/wz/deepseek-v4-pro'],
          createdAt: '',
          updatedAt: ''
        }
      ],
      models: ['Fast', 'quick', 'anthropic/claude-fable-5', 'weize/wz/deepseek-v4-pro'],
      customModels: [
        {
          rawId: 'anthropic/claude-fable-5',
          scopedId: 'weize/anthropic/claude-fable-5',
          providerAlias: 'openai-compatible-chat-5963',
          providerName: 'Weize Router',
          prefix: 'weize'
        }
      ],
      connections: [],
      nodes: [
        {
          id: 'openai-compatible-chat-5963',
          type: 'openai-compatible',
          name: 'Weize Router',
          data: { baseUrl: 'https://weizerouter.web.id/v1', prefix: 'weize' },
          createdAt: '',
          updatedAt: ''
        }
      ]
    });
    assert.deepEqual(playgroundOpts, [
      { value: 'Fast', label: 'Fast (fallback)', kind: 'combo', meta: 'Combo' },
      { value: 'quick', label: 'quick -> Fast', kind: 'alias', meta: 'Alias' },
      {
        value: 'weize/anthropic/claude-fable-5',
        label: 'weize/anthropic/claude-fable-5',
        kind: 'model',
        meta: 'Weize Router'
      },
      {
        value: 'weize/wz/deepseek-v4-pro',
        label: 'weize/wz/deepseek-v4-pro',
        kind: 'model',
        meta: 'Weize Router'
      }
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
    assert.deepEqual(buildChatCompletionRequest('fast', 'Hello!', ' Be concise ', [], true, 'key-1'), {
      model: 'fast',
      messages: [
        { role: 'system', content: 'Be concise' },
        { role: 'user', content: 'Hello!' }
      ],
      stream: true,
      apiKeyId: 'key-1'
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
    assert.equal(APP_ROUTES.playground, '/dashboard/playground');
    assert.equal(APP_ROUTES.legacyChat, '/dashboard/chat');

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

describe('encrypted backup v2 helpers', () => {
  it('requires 12 characters for the backup passphrase', () => {
    assert.equal(isValidBackupPassphrase('short'), false);
    assert.equal(isValidBackupPassphrase('exactly12chr'), true);
    assert.equal(isValidBackupPassphrase('a long backup passphrase'), true);
  });

  it('validates password, passphrase length, and passphrase confirmation before export', async () => {
    assert.ok(/password is required/i.test(validateBackupExportInput('', 'exactly12chr', 'exactly12chr')));
    assert.ok(/at least 12 characters/i.test(validateBackupExportInput('pwd', 'short', 'short')));
    assert.ok(/do not match/i.test(validateBackupExportInput('pwd', 'exactly12chr', '')));
    assert.ok(/do not match/i.test(validateBackupExportInput('pwd', 'exactly12chr', 'Exactly12chr')));
    assert.ok(/do not match/i.test(validateBackupExportInput('pwd', 'exactly12chr', 'exactly12chr ')));
    assert.equal(validateBackupExportInput('pwd', 'exactly12chr', 'exactly12chr'), '');
    assert.equal(validateBackupExportInput('pwd', 'kata-sandi-🔐1', 'kata-sandi-🔐1'), '');

    const origFetch = globalThis.fetch;
    let fetchCalls = 0;
    try {
      globalThis.fetch = (async () => {
        fetchCalls += 1;
        return new Response(
          JSON.stringify({
            format: 'routrix-encrypted-export-v2',
            schemaVersion: 7,
            summary: { providerConnections: 1, providerNodes: 0, proxyPools: 0, apiKeys: 2, requestDetails: 0 },
            ciphertext: 'AAAA'
          }),
          { status: 200, headers: { 'content-type': 'application/json' } }
        );
      }) as typeof fetch;

      const ui = createActionState();
      ui.notice = 'stale notice';
      const rejected = await exportDatabaseAction(ui, 'pwd', 'long-passphrase', 'different-passphrase');
      assert.equal(rejected, null);
      assert.equal(fetchCalls, 0);
      assert.equal(ui.notice, '');
      assert.ok(/do not match/i.test(ui.errorMsg));

      const exported = await exportDatabaseAction(ui, 'pwd', 'long-passphrase', 'long-passphrase');
      assert.ok(exported);
      assert.equal(fetchCalls, 1);
      assert.equal(ui.errorMsg, '');
      assert.equal(exported.summary.apiKeys, 2);
    } finally {
      globalThis.fetch = origFetch;
    }
  });

  it('detects v2 envelopes and reads counts from the clear-text summary', () => {
    const envelope = {
      format: 'routrix-encrypted-export-v2',
      schemaVersion: 7,
      summary: { providerConnections: 2, providerNodes: 1, proxyPools: 0, apiKeys: 3, combos: 4 },
      ciphertext: 'AAAA'
    };
    assert.equal(detectImportBundleFormat(envelope), 'routrix-v2');
    assert.equal(
      detectImportBundleFormat({ format: 'routrix-encrypted-export-v2', schemaVersion: 7 }),
      'unknown'
    );
    const preview = summarizeImportCandidate(JSON.stringify(envelope));
    assert.equal(preview.valid, true);
    assert.equal(preview.format, 'routrix-v2');
    assert.deepEqual(preview.counts, {
      connections: 2,
      nodes: 1,
      proxyPools: 0,
      keys: 3,
      combos: 4,
      customModels: 0
    });
    assert.deepEqual(buildExportSummary(envelope), {
      schemaVersion: 7,
      format: 'routrix-encrypted-export-v2',
      providerConnections: 2,
      providerNodes: 1,
      proxyPools: 0,
      apiKeys: 3,
      requestDetails: 0
    });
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

describe('default password and forced change', () => {
  const json = (body: unknown, status = 200) =>
    new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
  const required = () => json({ error: 'password_change_required' }, 403);

  async function withFetch(
    handler: (url: string, init?: RequestInit) => Response,
    run: (calls: string[]) => Promise<void>
  ) {
    const origFetch = globalThis.fetch;
    const calls: string[] = [];
    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      calls.push(`${init?.method ?? 'GET'} ${url}`);
      return handler(url, init);
    }) as typeof fetch;
    try {
      await run(calls);
    } finally {
      globalThis.fetch = origFetch;
    }
  }

  it('reports the default password flag only when require-login says so', async () => {
    await withFetch(() => json({ requireLogin: true, defaultPassword: true }), async () => {
      assert.equal(await fetchDefaultPassword(), true);
      assert.equal(await requireSession(), 'password-change-required');
    });
    await withFetch(() => json({ requireLogin: true, defaultPassword: false }), async () => {
      assert.equal(await fetchDefaultPassword(), false);
      assert.equal(await requireSession(), 'authenticated');
    });
    await withFetch(
      (url) => (url === API_ROUTES.settingsRequireLogin ? json({}, 503) : json({})),
      async () => {
        assert.equal(await fetchDefaultPassword(), false);
        assert.equal(await requireSession(), 'authenticated');
      }
    );
  });

  it('turns a 403 password_change_required into its own state without refresh or redirect', async () => {
    const redirects: string[] = [];
    let notified = 0;
    const unsubscribe = onPasswordChangeRequired(() => (notified += 1));
    const options = { redirect: (url: string) => redirects.push(url) };
    try {
      await withFetch(
        (url) => (url === API_ROUTES.auth.csrf ? json({ csrfToken: 't' }) : required()),
        async (calls) => {
          const read = await apiRequest('/api/providers', options);
          const write = await apiRequest('/api/providers', { ...options, method: 'POST', body: {} });
          for (const result of [read, write]) {
            assert.equal(result.ok, false);
            assert.equal(result.status, 403);
          }
          assert.equal(notified, 2);
          assert.deepEqual(calls, [
            'GET /api/providers',
            `GET ${API_ROUTES.auth.csrf}`,
            'POST /api/providers'
          ]);

          assert.equal(await submitChat(options), 'password-change-required');
          const chat = await sendGatewayChatAction(
            { model: 'smart', messages: [{ role: 'user', content: 'hi' }], stream: false },
            undefined,
            options
          );
          assert.equal(chat.kind, 'error');
          assert.equal(calls.some((call) => call.includes(API_ROUTES.auth.refresh)), false);
        }
      );

      let reads = 0;
      await withFetch(
        (url) => {
          if (url === API_ROUTES.auth.refresh) return json({});
          reads += 1;
          return reads === 1 ? json({}, 401) : required();
        },
        async () => {
          assert.equal((await apiRequest('/api/providers', options)).status, 403);
        }
      );
      assert.equal(notified, 5);

      await withFetch(() => json({ error: 'model access denied' }, 403), async () => {
        const other = await apiRequest('/api/providers', options);
        assert.deepEqual(other, { ok: false, status: 403, error: 'model access denied' });
      });
      assert.equal(notified, 5);
      assert.deepEqual(redirects, []);
    } finally {
      unsubscribe();
    }
  });

  it('validates the new password by byte length and confirmation', async () => {
    assert.equal(validatePasswordChange('old', 'long-enough', 'long-enough'), '');
    assert.equal(validatePasswordChange('old', 'é'.repeat(4), 'é'.repeat(4)), '');
    assert.equal(validatePasswordChange('old', 'x'.repeat(4096), 'x'.repeat(4096)), '');
    assert.ok(/current/i.test(validatePasswordChange('', 'long-enough', 'long-enough')));
    assert.ok(/8 to 4096/.test(validatePasswordChange('old', 'short', 'short')));
    assert.ok(/8 to 4096/.test(validatePasswordChange('old', 'é'.repeat(2049), 'é'.repeat(2049))));
    assert.ok(/match/i.test(validatePasswordChange('old', 'long-enough', 'long-enougH')));

    let submitted = 0;
    const change = async () => {
      submitted += 1;
      return { ok: true as const };
    };
    const blocked = await submitPasswordChange(
      { current: 'old', next: 'long-enough', confirm: 'different' },
      change
    );
    assert.equal(blocked.ok, false);
    assert.equal(submitted, 0);
    const sent = await submitPasswordChange(
      { current: 'old', next: 'long-enough', confirm: 'long-enough' },
      change
    );
    assert.deepEqual(sent, { ok: true });
    assert.equal(submitted, 1);
  });

  it('posts the change once with a fresh CSRF token and refetches it afterwards', async () => {
    let issued = 0;
    const sent: Array<{ token: string; body: unknown }> = [];
    await withFetch(
      (url, init) => {
        if (url === API_ROUTES.auth.csrf) return json({ csrfToken: `csrf-${(issued += 1)}` });
        const headers = init?.headers as Record<string, string>;
        sent.push({ token: headers[AUTH_HEADERS.csrfToken], body: JSON.parse(String(init?.body)) });
        return json({});
      },
      async () => {
        assert.deepEqual(await changePassword('old-password', 'new-password'), { ok: true });
        await authenticatedMutation('/api/providers', 'POST', {});
      }
    );
    assert.deepEqual(sent[0], {
      token: 'csrf-1',
      body: { currentPassword: 'old-password', newPassword: 'new-password' }
    });
    assert.equal(sent[1].token, 'csrf-2');
  });

  it('shows change errors without retrying the POST', async () => {
    const redirects: string[] = [];
    const redirect = (url: string) => redirects.push(url);
    const cases: Array<[number, RegExp]> = [
      [401, /current password is incorrect/i],
      [429, /too many attempts/i],
      [400, /rejected/i],
      [413, /too large/i],
      [503, /unavailable/i]
    ];
    for (const [status, message] of cases) {
      await withFetch(
        (url) => {
          if (url === API_ROUTES.auth.csrf) return json({ csrfToken: 't' });
          if (url === API_ROUTES.auth.session) return json({ authenticated: true });
          return json({ error: 'nope' }, status);
        },
        async (calls) => {
          const result = await changePassword('old-password', 'new-password', redirect);
          assert.equal(result.ok, false);
          assert.ok(message.test(result.ok ? '' : result.error));
          assert.equal(calls.filter((call) => call === `POST ${API_ROUTES.auth.password}`).length, 1);
          assert.equal(calls.some((call) => call.includes(API_ROUTES.auth.refresh)), false);
        }
      );
    }
    assert.deepEqual(redirects, []);

    await withFetch(
      (url) => (url === API_ROUTES.auth.csrf ? json({ csrfToken: 't' }) : json({}, 401)),
      async () => {
        const result = await changePassword('old-password', 'new-password', redirect);
        assert.equal(result.ok, false);
      }
    );
    assert.deepEqual(redirects, [APP_ROUTES.login]);
  });
});

describe('API key limits pure logic', () => {
  it('initializes null limits as unlimited and validates positive safe integers only', () => {
    const draft = limitsDraftFromMeta({
      id: 'k-1',
      name: 'Key 1',
      machineId: null,
      isActive: true,
      createdAt: '2026-12-13T00:00:00Z',
      accessRestricted: true,
      accessAllow: 'openai/*',
      dailyTokenLimit: null,
      monthlyTokenLimit: 5000,
      lifetimeTokenLimit: null,
      rpmLimit: 30,
      concurrentLimit: null
    });
    assert.equal(draft.dailyTokenLimit.unlimited, true);
    assert.equal(draft.monthlyTokenLimit.unlimited, false);
    assert.equal(draft.monthlyTokenLimit.rawValue, '5000');
    assert.equal(draft.rpmLimit.rawValue, '30');

    // Unchecked with blank input does not coerce blank to zero.
    draft.dailyTokenLimit = { unlimited: false, rawValue: '   ' };
    assert.equal(buildLimitsPayload(draft).ok, false);

    // Rejects zero, negative, decimal, non-numeric, and > MAX_SAFE_INTEGER.
    for (const bad of ['0', '-5', '1.5', '10abc', String(MAX_SAFE_LIMIT + 1)]) {
      draft.dailyTokenLimit = { unlimited: false, rawValue: bad };
      assert.equal(buildLimitsPayload(draft).ok, false, `expected invalid for ${bad}`);
    }

    // Valid partial payload contains only the five limit keys and preserves none of access/name.
    draft.dailyTokenLimit = { unlimited: false, rawValue: '1000' };
    const built = buildLimitsPayload(draft);
    assert.equal(built.ok, true);
    if (built.ok) {
      assert.deepEqual(Object.keys(built.payload).sort(), [
        'concurrentLimit',
        'dailyTokenLimit',
        'lifetimeTokenLimit',
        'monthlyTokenLimit',
        'rpmLimit'
      ]);
      assert.deepEqual(built.payload, {
        dailyTokenLimit: 1000,
        monthlyTokenLimit: 5000,
        lifetimeTokenLimit: null,
        rpmLimit: 30,
        concurrentLimit: null
      });
    }
  });

  it('formats committed usage and limits concisely without live telemetry claims', () => {
    const summary = formatKeyLimitSummary({
      id: 'k-2',
      name: 'Key 2',
      machineId: null,
      isActive: true,
      createdAt: '2026-12-13T00:00:00Z',
      accessRestricted: false,
      accessAllow: null,
      dailyTokenLimit: 1500,
      monthlyTokenLimit: null,
      lifetimeTokenLimit: 9000,
      rpmLimit: 12,
      concurrentLimit: null,
      usage: { dailyTokens: 120, monthlyTokens: 450, lifetimeTokens: 890 }
    });
    assert.equal(summary.hasAnyLimit, true);
    assert.deepEqual(
      summary.items.map((item) => item.text),
      [
        'Daily: 120 / 1,500 tokens',
        'Total: 890 / 9,000 tokens',
        'Speed: 12 req/min'
      ]
    );

    const noLimits = formatKeyLimitSummary({
      id: 'k-3',
      name: 'Key 3',
      machineId: null,
      isActive: true,
      createdAt: '2026-12-13T00:00:00Z',
      accessRestricted: false,
      accessAllow: null,
      usage: { dailyTokens: 0, monthlyTokens: 0, lifetimeTokens: 320 }
    });
    assert.equal(noLimits.hasAnyLimit, false);
    assert.deepEqual(noLimits.items, []);
    assert.equal(noLimits.emptyLabel, 'No limits · 320 tokens used');
  });
});

describe('daily usage presentation', () => {
  it('formats zero, small nonzero and invalid costs', () => {
    assert.equal(formatEstimatedUsd(0), '$0.0000');
    assert.equal(formatEstimatedUsd(0.00000001), '$1.00e-8');
    assert.equal(formatEstimatedUsd(1.25), '$1.2500');
    assert.equal(formatEstimatedUsd(NaN), '—');
    assert.equal(formatEstimatedUsd(null), '—');
  });

  it('sorts dates without mutation and preserves zeros', () => {
    const rows = [
      { dateKey: '2026-12-02', data: { requests: 0, totalTokens: 0, cost: 0 } },
      { dateKey: '2026-12-01', data: { requests: 2, totalTokens: 5, cost: 0.01 } }
    ];
    const before = structuredClone(rows);
    const result = dailyUsage(rows);
    assert.deepEqual(result.map((day) => day.dateKey), ['2026-12-01', '2026-12-02']);
    assert.deepEqual(result[1], { dateKey: '2026-12-02', requests: 0, tokens: 0, cost: 0 });
    assert.deepEqual(rows, before);
  });

  it('scales each selected metric independently and leaves zero values at zero', () => {
    const days = dailyUsage([
      { dateKey: '2026-01-01', data: { requests: 10, totalTokens: 50, cost: 0 } },
      { dateKey: '2026-01-02', data: { requests: 5, totalTokens: 100, cost: 0.001 } }
    ]);
    assert.deepEqual(dailyBarWidths(days, 'requests'), [100, 50]);
    assert.deepEqual(dailyBarWidths(days, 'tokens'), [50, 100]);
    assert.deepEqual(dailyBarWidths(days, 'cost'), [0, 100]);
    assert.deepEqual(dailyBarWidths(dailyUsage([{ dateKey: '2026-01-01', data: { requests: 0, totalTokens: 0, cost: 0 } }]), 'cost'), [0]);
    assert.deepEqual(dailyBarWidths([], 'requests'), []);
  });

  it('handles missing, empty, single and invalid daily values', () => {
    assert.deepEqual(dailyUsage(null), []);
    assert.deepEqual(dailyUsage([]), []);
    assert.deepEqual(dailyUsage([{ dateKey: '2026-01-01', data: { requests: NaN } }]), [
      { dateKey: '2026-01-01', requests: null, tokens: null, cost: null }
    ]);
  });
});

describe('usage period and pagination queries', () => {
  it('builds bounded usage breakdown routes for all and selected periods', () => {
    assert.equal(API_ROUTES.usageBreakdown, '/api/usage/breakdown');
    assert.equal(usageBreakdownRoute('all'), '/api/usage/breakdown?limit=10');
    assert.equal(usageBreakdownRoute('7d'), '/api/usage/breakdown?period=7d&limit=10');
  });
  it('builds default and filtered query routes', () => {
    assert.equal(buildUsageQuery(), '');
    assert.equal(usageStatsRoute('all'), '/api/usage/stats');
    for (const period of ['today', '24h', '7d', '30d', '60d'] as const) {
      assert.equal(usageStatsRoute(period), `/api/usage/stats?period=${period}`);
      assert.equal(usageHistoryRoute(period, 2), `/api/usage/history?period=${period}&page=2&pageSize=10`);
    }
    assert.equal(usageHistoryRoute('all', 1), '/api/usage/history?page=1&pageSize=10');
    assert.equal(usageHistoryRoute('all', 3, 50), '/api/usage/history?page=3&pageSize=50');
  });

  it('builds metadata-only request detail filters and pagination', () => {
    assert.equal(buildUsageDetailsQuery(), '?page=1&pageSize=10');
    assert.equal(
      buildUsageDetailsQuery({ provider: 'Open AI', model: 'gpt/4', status: 200, startDate: '2026-01-01', endDate: '2026-01-31' }, 2, 25),
      '?provider=Open+AI&model=gpt%2F4&status=200&startDate=2026-01-01&endDate=2026-01-31&page=2&pageSize=25'
    );
    assert.equal(usageDetailsRoute(), '/api/usage/request-details?page=1&pageSize=10');
    assert.equal(usageDetailsRoute({}, 1, 100), '/api/usage/request-details?page=1&pageSize=100');
  });

  it('bounds history pages using metadata including empty results', () => {
    assert.equal(clampUsagePage(4, 0), 1);
    assert.equal(clampUsagePage(0, 3), 1);
    assert.equal(clampUsagePage(2, 3), 2);
    assert.equal(clampUsagePage(5, 3), 3);
  });

  it('builds live topology layout, deduplicates providers, and normalizes SSE snapshots', () => {
    assert.equal(API_ROUTES.usageStream, '/api/usage/stream');
    const providers = deduplicateTopologyProviders(
      [
        { provider: 'openai', name: 'Primary OpenAI', isActive: true },
        { provider: 'openai', name: 'Secondary OpenAI', isActive: true },
        { provider: 'anthropic-node-1', name: '', isActive: true },
        { provider: 'groq', name: 'Disabled Groq', isActive: false }
      ],
      [{ id: 'anthropic-node-1', name: 'Weize Router' }]
    );
    assert.deepEqual(providers.map((p) => [p.provider, p.name]), [
      ['openai', 'Primary OpenAI'],
      ['anthropic-node-1', 'Weize Router']
    ]);

    const layout = buildTopologyLayout(providers, new Set(['openai']), 'anthropic-node-1', null);
    assert.equal(layout.hub.activeCount, 1);
    assert.equal(layout.nodes.length, 2);
    assert.equal(layout.edges.find((e) => e.provider === 'openai')?.state, 'active');
    assert.equal(layout.edges.find((e) => e.provider === 'anthropic-node-1')?.state, 'last');

    const emptyLayout = buildTopologyLayout([], new Set(), null, null);
    assert.equal(emptyLayout.nodes.length, 0);
    assert.equal(emptyLayout.edges.length, 0);

    const snapshot = normalizeLiveSnapshot({
      activeRequests: [{ provider: 'openai', model: 'gpt-4o', startedAt: 100 }],
      recentRequests: [{ timestamp: '2026-01-01T00:00:00Z', provider: 'openai', model: 'gpt-4o', promptTokens: 10, completionTokens: 5, cachedTokens: 3, status: 200 }],
      lastProvider: 'openai',
      errorProvider: null
    });
    assert.equal(snapshot?.activeRequests.length, 1);
    assert.equal(snapshot?.recentRequests[0].cachedTokens, 3);
    assert.equal(normalizeLiveSnapshot(null), null);
    assert.equal(formatRelativeAge('2026-01-01T00:00:00Z', Date.parse('2026-01-01T00:00:45Z')), '45s ago');
    assert.equal(formatRelativeAge('2026-01-01T00:00:00Z', Date.parse('2026-01-01T00:03:00Z')), '3m ago');
  });
});

describe('daily area chart geometry and breakdown grouping', () => {
  it('formats axis metric values across tokens, requests, and cost', () => {
    assert.equal(formatMetricAxisValue(2_500_000, 'tokens'), '2.5M');
    assert.equal(formatMetricAxisValue(1_500, 'tokens'), '1.5K');
    assert.equal(formatMetricAxisValue(42, 'requests'), '42');
    assert.equal(formatMetricAxisValue(0.25, 'cost'), '$0.2500');
  });

  it('buildAreaChartGeometry computes SVG paths, ticks, and single-day edge cases', () => {
    const geom = buildAreaChartGeometry(
      [
        { dateKey: '2026-12-12', requests: 10, tokens: 1000, cost: 0.1 },
        { dateKey: '2026-12-13', requests: 20, tokens: 4000, cost: 0.4 },
        { dateKey: '2026-12-14', requests: 5, tokens: 500, cost: 0.05 }
      ],
      'tokens'
    );
    assert.equal(geom.points.length, 3);
    assert.equal(geom.yTicks.length, 5);
    assert.ok(geom.linePath.startsWith('M '));
    assert.ok(geom.areaPath.endsWith('Z'));

    const single = buildAreaChartGeometry(
      [{ dateKey: '2026-12-14', requests: 0, tokens: 0, cost: 0 }],
      'tokens'
    );
    assert.equal(single.points.length, 1);
    assert.equal(single.areaPath, '');
  });

  it('allocateCosts splits non-cached input, cached, and output cost proportionally', () => {
    const split = allocateCosts(1000, 200, 500, 1.5);
    assert.ok(Math.abs(split.inputCost - 0.8) < 1e-9);
    assert.ok(Math.abs(split.cachedCost - 0.2) < 1e-9);
    assert.ok(Math.abs(split.outputCost - 0.5) < 1e-9);
    assert.deepEqual(allocateCosts(0, 0, 0, 1.0), { inputCost: 0, cachedCost: 0, outputCost: 0 });
  });

  it('groupModelBreakdownRows groups modelDetails by resolved model and preserves combo aliases', () => {
    const groups = groupModelBreakdownRows({
      period: 'all',
      start: null,
      end: null,
      limit: 10,
      providers: { items: [], truncated: false },
      models: { items: [], truncated: false },
      accounts: { items: [], truncated: false },
      apiKeys: { items: [], truncated: false },
      modelDetails: [
        {
          model: 'cx/gpt-6.1-sol',
          providerId: 'openai-1',
          providerLabel: 'Weize Router',
          providerMissing: false,
          requestedModel: 'Fast',
          requests: 12,
          lastUsed: '2026-12-14T02:00:00.000Z',
          promptTokens: 600,
          completionTokens: 200,
          cachedTokens: 100,
          totalTokens: 800,
          cost: 0.8
        },
        {
          model: 'cx/gpt-6.1-sol',
          providerId: 'openai-2',
          providerLabel: 'Backup OpenAI',
          providerMissing: false,
          requestedModel: null,
          requests: 4,
          lastUsed: '2026-12-14T01:00:00.000Z',
          promptTokens: 400,
          completionTokens: 100,
          cachedTokens: 0,
          totalTokens: 500,
          cost: 0.5
        }
      ]
    });

    assert.equal(groups.length, 1);
    assert.equal(groups[0].groupKey, 'cx/gpt-6.1-sol');
    assert.equal(groups[0].summary.providerLabel, '—');
    assert.equal(groups[0].summary.requests, 16);
    assert.equal(groups[0].summary.lastUsed, '2026-12-14T02:00:00.000Z');
    assert.equal(groups[0].children.length, 2);
    assert.equal(groups[0].children[0].providerLabel, 'Weize Router');
    assert.equal(groups[0].children[0].requestedModel, 'Fast');
    assert.equal(groups[0].children[1].requestedModel, null);
  });
});

describe('UTC calendar modal helpers', () => {
  it('parses strict YYYY-MM-DD UTC dates and formats month shifts accurately', () => {
    assert.deepEqual(parseUtcDateKey('2026-01-15'), { year: 2026, month: 0, day: 15 });
    assert.equal(parseUtcDateKey('2026-02-30'), null);
    assert.equal(parseUtcDateKey('invalid'), null);
    assert.equal(formatUtcDateKey(2026, 0, 5), '2026-01-05');
    assert.deepEqual(shiftUtcMonth(2026, 0, -1), { year: 2025, month: 11 });
    assert.deepEqual(shiftUtcMonth(2026, 11, 1), { year: 2027, month: 0 });
    assert.deepEqual(initialCalendarMonth(null, '2026-03-10'), { year: 2026, month: 2 });
  });

  it('builds 42-day Monday-first grid and advances range selection chronologically', () => {
    const grid = buildUtcCalendarDays(2026, 0);
    assert.equal(grid.length, 42);
    assert.equal(grid.filter((d) => d.inMonth).length, 31);

    const first = nextRangeSelection(null, null, '2026-01-20');
    assert.deepEqual(first, { startDate: '2026-01-20', endDate: null });
    const reversed = nextRangeSelection(first.startDate, first.endDate, '2026-01-05');
    assert.deepEqual(reversed, { startDate: '2026-01-05', endDate: '2026-01-20' });
    assert.equal(isDateInRange('2026-01-12', reversed.startDate, reversed.endDate), true);
    assert.equal(isDateInRange('2026-01-25', reversed.startDate, reversed.endDate), false);
  });
});

describe('shared user-timezone datetime helpers and detail blocks', () => {
  it('converts UTC ISO timestamps to the requested user locale/timezone and preserves date-only strings', () => {
    assert.equal(formatUserDateTime('2026-12-14T09:46:12Z', '—', 'Asia/Jakarta', 'id-ID'), 'Senin, 14 Des 2026, 16:46:12 WIB');
    assert.equal(formatUserDateTime('2026-12-11T20:00:00Z', '—', 'Asia/Jakarta', 'id-ID'), 'Sabtu, 12 Des 2026, 03:00:00 WIB');
    assert.equal(formatUserDate('2026-12-11T20:00:00Z', '-', 'Asia/Jakarta'), '2026-12-12');
    assert.equal(formatUserDateTime('2026-01-01', '—', 'Asia/Jakarta', 'id-ID'), '2026-01-01');
    assert.equal(formatUserDateTime('', '—'), '—');
    assert.equal(formatUserDateTime('not-a-date', '—'), 'not-a-date');
    assert.equal(formatUserTimeZoneLabel('Asia/Jakarta'), 'Asia/Jakarta');
  });

  it('extractRequestDetailBlocks splits provider, request, and response blocks with error preview', () => {
    const blocks = extractRequestDetailBlocks({
      id: 'req-1',
      timestamp: '2026-12-14T09:46:12Z',
      provider: 'weize-1',
      model: 'cx/gpt-6.1-sol',
      connectionId: null,
      status: 401,
      data: {
        request: {
          requestedModel: 'Fast',
          resolvedModel: 'cx/gpt-6.1-sol',
          headers: { authorization: '[REDACTED]', 'content-type': 'application/json' }
        },
        provider: {
          response: {
            status: 401,
            disconnected: false,
            headers: { server: 'nginx' },
            body: { error: { message: 'Invalid API key' } }
          }
        }
      }
    });

    assert.equal(blocks.requestedModel, 'Fast');
    assert.equal(blocks.resolvedModel, 'cx/gpt-6.1-sol');
    assert.equal(blocks.responseStatus, 401);
    assert.equal(blocks.providerDisconnected, false);
    assert.equal(blocks.requestHeaders.length, 2);
    assert.equal(blocks.responseHeaders.length, 1);
    assert.ok(blocks.errorBodyText?.includes('Invalid API key'));
    assert.ok(blocks.requestSummary.includes('Fast → cx/gpt-6.1-sol'));
    assert.ok(blocks.responseSummary.includes('Error body captured'));
  });

  it('resolves provider icon aliases, sanitizes unsafe IDs, and caches missing icons', () => {
    resetMissingProviderIcons();
    assert.equal(resolveProviderIconId('openai'), 'openai');
    assert.equal(resolveProviderIconId('openai-compatible'), 'oai-cc');
    assert.equal(resolveProviderIconId('openai-responses'), 'oai-r');
    assert.equal(resolveProviderIconId('anthropic-compatible'), 'anthropic-m');
    assert.equal(resolveProviderIconId('vercel-ai-gateway'), 'vercel');
    assert.equal(resolveProviderIconId('  DeepSeek  '), 'deepseek');
    assert.equal(getProviderIconSrc('openai-compatible'), '/providers/oai-cc.png');

    // Path traversal or unsafe characters are rejected
    assert.equal(resolveProviderIconId('../secret'), '');
    assert.equal(getProviderIconSrc('foo/bar'), null);
    assert.equal(getProviderIconSrc(''), null);

    // Session cache remembers 404s for both original ID and its alias
    markProviderIconMissing('vercel-ai-gateway');
    assert.equal(getProviderIconSrc('vercel-ai-gateway'), null);
    assert.equal(getProviderIconSrc('vercel'), null);
    resetMissingProviderIcons();
    assert.equal(getProviderIconSrc('vercel-ai-gateway'), '/providers/vercel.png');
  });
});

describe('pricing catalog sync settings helpers', () => {
  it('extracts defaults, validates intervals, and builds reset-to-defaults patch', () => {
    assert.deepEqual(extractPricingSyncValues({}), DEFAULT_PRICING_SYNC_VALUES);
    assert.deepEqual(
      extractPricingSyncValues({ pricingSyncEnabled: false, pricingSyncIntervalHours: 168 }),
      { pricingSyncEnabled: false, pricingSyncIntervalHours: 168 }
    );
    assert.deepEqual(
      extractPricingSyncValues({ pricingSyncEnabled: 'yes', pricingSyncIntervalHours: 999 }),
      DEFAULT_PRICING_SYNC_VALUES
    );
    assert.equal(isValidPricingSyncInterval(6), true);
    assert.equal(isValidPricingSyncInterval(12), true);
    assert.equal(isValidPricingSyncInterval(24), true);
    assert.equal(isValidPricingSyncInterval(168), true);
    assert.equal(isValidPricingSyncInterval(48), false);
    assert.deepEqual(buildPricingSyncPatch(DEFAULT_PRICING_SYNC_VALUES), {
      pricingSyncEnabled: true,
      pricingSyncIntervalHours: 24
    });
  });
});

describe('playground stream outcomes', () => {
  const payload = { model: 'fast', messages: [{ role: 'user' as const, content: 'hi' }], stream: true };
  const sse = (data: unknown) => `data: ${typeof data === 'string' ? data : JSON.stringify(data)}\n\n`;
  const delta = (value: Record<string, unknown>, finish: string | null = null) =>
    sse({ choices: [{ delta: value, finish_reason: finish }] });

  function send(chunks: string[], failure?: Error, onDelta?: Parameters<typeof sendGatewayChatAction>[1]) {
    const queue = [...chunks];
    const body = new ReadableStream<Uint8Array>({
      pull(controller) {
        const next = queue.shift();
        if (next !== undefined) controller.enqueue(new TextEncoder().encode(next));
        else if (failure) controller.error(failure);
        else controller.close();
      }
    });
    return sendGatewayChatAction(payload, onDelta, {
      mutate: async () => ({
        kind: 'response',
        response: new Response(body, { headers: { 'content-type': 'text/event-stream' } })
      })
    });
  }

  const ok = { kind: 'ok', status: 200, content: 'Hel', model: null, usage: null };

  it('keeps partial text and the reason when the gateway reports an error mid-stream', async () => {
    const outcome = await send([
      delta({ content: 'Hel' }),
      sse({ error: { message: 'Upstream stalled.', type: 'api_error', code: 'idle_timeout' } }),
      sse('[DONE]')
    ]);
    assert.deepEqual(outcome, {
      kind: 'error',
      status: 504,
      error: 'Upstream stalled.',
      code: 'idle_timeout',
      partial: { content: 'Hel', reasoning: '' }
    });
  });

  it('catches an accounting error that follows [DONE]', async () => {
    const outcome = await send([
      delta({ content: 'Hel' }, 'stop'),
      sse('[DONE]'),
      `event: error\n${sse({ error: 'usage accounting persistence failed', code: 'usage_persistence_failed' })}`
    ]);
    assert.equal(outcome.kind, 'error');
    assert.equal(outcome.kind === 'error' && outcome.code, 'usage_persistence_failed');
    assert.equal(outcome.kind === 'error' && outcome.partial?.content, 'Hel');
  });

  it('treats EOF without [DONE] or finish_reason as an interrupted stream', async () => {
    for (const chunks of [[delta({ content: 'Hel' })], [delta({ content: 'Hel' }), 'data: {"cho']]) {
      assert.deepEqual(await send(chunks), {
        kind: 'error',
        status: 502,
        error: 'The response stream was interrupted before it finished.',
        partial: { content: 'Hel', reasoning: '' }
      });
    }
    assert.deepEqual(await send([delta({ content: 'Hel' }, 'stop')]), ok);
    assert.deepEqual(await send([delta({ content: 'Hel' }), sse('[DONE]')]), ok);
  });

  it('keeps partial text when the network read throws, and treats a user abort as success', async () => {
    const broken = await send([delta({ content: 'Hel' })], new TypeError('network error'));
    assert.equal(broken.kind, 'error');
    assert.equal(broken.kind === 'error' && broken.partial?.content, 'Hel');

    const abort = new DOMException('stopped', 'AbortError');
    assert.deepEqual(await send([delta({ content: 'Hel' })], abort), ok);
  });

  it('stops a request before any answer, whether it streams or not', async () => {
    for (const stream of [true, false]) {
      const controller = new AbortController();
      const outcome = await sendGatewayChatAction({ ...payload, stream }, undefined, {
        signal: controller.signal,
        mutate: async (_path, _method, _body, _headers, signal) => {
          assert.equal(signal, controller.signal);
          controller.abort();
          return { kind: 'unavailable' };
        }
      });
      assert.deepEqual(outcome, { kind: 'stopped' });
    }

    const controller = new AbortController();
    const body = new ReadableStream<Uint8Array>({
      start(stream) {
        controller.signal.addEventListener('abort', () => stream.error(controller.signal.reason));
      }
    });
    const pending = sendGatewayChatAction({ ...payload, stream: false }, undefined, {
      signal: controller.signal,
      mutate: async () => ({ kind: 'response', response: new Response(body) })
    });
    setTimeout(() => controller.abort(), 5);
    assert.deepEqual(await pending, { kind: 'stopped' });
  });

  it('separates reasoning from the answer and shows a refusal as the answer', async () => {
    assert.equal(extractSseDelta('{"choices":[{"delta":{"reasoning_content":"think"}}]}').reasoningDelta, 'think');
    assert.equal(extractSseDelta('{"choices":[{"delta":{"refusal":"No."}}]}').refusalDelta, 'No.');

    const seen: (string | undefined)[] = [];
    const outcome = await send(
      [delta({ reasoning_content: 'a' }), delta({ reasoning: 'b' }), delta({ refusal: 'No.' }, 'stop'), sse('[DONE]')],
      undefined,
      (value) => seen.push(value.reasoning)
    );
    assert.deepEqual(outcome, { ...ok, content: 'No.', reasoning: 'ab' });
    assert.deepEqual(seen, ['a', 'ab', 'ab']);
  });

  it('reads reasoning and refusal from non-stream responses', () => {
    const reasoned = extractChatResponse({
      choices: [{ message: { content: null, reasoning_content: 'think' } }]
    });
    assert.equal(reasoned.ok && reasoned.reasoning, 'think');
    assert.equal(reasoned.content, '');
    assert.equal(extractChatResponse({ choices: [{ message: { content: null, refusal: 'No.' } }] }).content, 'No.');
  });

  it('never sends reasoning back in the next request', () => {
    const history = [{ role: 'assistant' as const, content: 'Answer', reasoning: 'secret' }];
    assert.deepEqual(buildChatCompletionRequest('fast', 'next', '', history)?.messages, [
      { role: 'assistant', content: 'Answer' },
      { role: 'user', content: 'next' }
    ]);
  });
});

describe('provider writes that need the dashboard password', () => {
  const typed = 'unit-reauth-value';
  const json = (body: unknown, status = 200) =>
    new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });
  const connection = buildConnectionPayload(
    { ...connectionDraftFromModel(null), name: 'Moved', baseUrl: 'https://other.example.test/v1' },
    'sk-unit-typed-key'
  );
  const node = buildNodePayload({ ...nodeDraftFromModel(null), name: 'Moved' });

  type Sent = { url: string; method: string; password: string | null; body: string };

  /** Fake server with a live session. `answer` replies to each provider write. */
  async function withServer(answer: (sent: Sent) => Response, run: (writes: Sent[], calls: string[]) => Promise<void>) {
    const origFetch = globalThis.fetch;
    const writes: Sent[] = [];
    const calls: string[] = [];
    globalThis.fetch = (async (input: RequestInfo | URL, init?: RequestInit) => {
      const url = String(input);
      calls.push(url);
      if (url === API_ROUTES.auth.csrf) return json({ csrfToken: 'csrf' });
      if (url === API_ROUTES.auth.session || url === API_ROUTES.auth.refresh) return json({});
      const sent = {
        url,
        method: init?.method ?? 'GET',
        password: new Headers(init?.headers).get(AUTH_HEADERS.reauthPassword),
        body: String(init?.body ?? '')
      };
      writes.push(sent);
      return answer(sent);
    }) as typeof fetch;
    try {
      await run(writes, calls);
    } finally {
      globalThis.fetch = origFetch;
    }
  }

  /** 403 without the header, 401 for a wrong password, success for the right one. */
  const guarded = (success: unknown) => (sent: Sent) => {
    if (sent.password === null) return json({ error: 'reauth_required' }, 403);
    return sent.password === typed ? json(success) : json({ error: 'unauthorized' }, 401);
  };

  const flows = [
    {
      name: 'connection update',
      success: { connection: { id: 'c1', name: 'Moved' } },
      method: 'PUT',
      url: API_ROUTES.providerById('c1'),
      run: (ui: ReturnType<typeof createActionState>, done: () => Promise<void>, password?: string) =>
        saveConnectionAction(ui, 'c1', connection, done, password)
    },
    {
      name: 'node create',
      success: { node: { id: node.id, name: 'Moved' } },
      method: 'POST',
      url: API_ROUTES.providerNodes,
      run: (ui: ReturnType<typeof createActionState>, done: () => Promise<void>, password?: string) =>
        saveNodeAction(ui, null, node, done, password)
    },
    {
      name: 'node update',
      success: { node: { id: 'n1', name: 'Moved' } },
      method: 'PUT',
      url: API_ROUTES.providerNodeById('n1'),
      run: (ui: ReturnType<typeof createActionState>, done: () => Promise<void>, password?: string) =>
        saveNodeAction(ui, 'n1', node, done, password)
    },
    {
      name: 'node delete',
      success: { deleted: true },
      method: 'DELETE',
      url: API_ROUTES.providerNodeById('n1'),
      run: (ui: ReturnType<typeof createActionState>, done: () => Promise<void>, password?: string) =>
        deleteNodeAction(ui, 'n1', done, 'Node', password)
    }
  ];

  for (const flow of flows) {
    it(`${flow.name}: asks for the password, then retries with the header`, async () => {
      await withServer(guarded(flow.success), async (writes, calls) => {
        const ui = createActionState();
        let saved = 0;
        const done = async () => {
          saved += 1;
        };

        const asked = await flow.run(ui, done);
        assert.ok(asked?.reason.endsWith('Confirm your dashboard password.'));
        assert.equal(asked?.error, '');
        assert.equal(ui.errorMsg, '');
        assert.deepEqual(ui.pending, []);

        const rejected = await flow.run(ui, done, 'not-the-password');
        assert.equal(rejected?.error, 'The password was not accepted. Nothing was changed.');
        assert.equal(ui.errorMsg, '');
        assert.equal(saved, 0);
        assert.ok(!calls.includes(API_ROUTES.auth.session), 'a wrong password must not end the session');

        assert.equal(await flow.run(ui, done, typed), null);
        assert.equal(saved, 1);
        assert.ok(ui.notice !== '');

        const last = writes.at(-1);
        assert.equal(last?.method, flow.method);
        assert.equal(last?.url, flow.url);
        assert.equal(last?.password, typed);
        assert.equal(writes[0].password, null);
        assert.equal(last?.body, writes[0].body);
        for (const sent of writes) {
          assert.ok(!sent.url.includes(typed) && !sent.body.includes(typed));
        }
      });
    });
  }

  it('keeps the password step when the retry fails for another reason', async () => {
    await withServer(() => json({ error: 'bad target' }, 400), async () => {
      const ui = createActionState();
      const step = await saveConnectionAction(ui, 'c1', connection, async () => {}, typed);
      assert.equal(step?.error, 'Request rejected (400): bad target');
      assert.equal(ui.errorMsg, '');
    });
  });

  it('shows other errors in the banner when no password was asked for', async () => {
    await withServer(() => json({ error: 'forbidden' }, 403), async () => {
      const ui = createActionState();
      assert.equal(await saveConnectionAction(ui, 'c1', connection, async () => {}), null);
      assert.equal(ui.errorMsg, 'forbidden');
    });
  });
});

describe('providers list and connection rows', () => {
  const conn = (id: string, isActive = true, data: Record<string, unknown> = {}) =>
    ({ id, isActive, data }) as never;

  it('shows a connection as healthy only after a passed test', () => {
    assert.deepEqual(connectionStatus(true), { tone: 'idle', text: 'Not tested' });
    assert.deepEqual(connectionStatus(true, { ok: true, message: '' }), { tone: 'ok', text: 'Healthy' });
    assert.deepEqual(
      connectionStatus(true, { ok: false, message: 'Connection "A" check failed (HTTP 401).' }),
      { tone: 'err', text: 'Failed · 401', detail: 'Connection "A" check failed (HTTP 401).' }
    );
    assert.deepEqual(connectionStatus(true, { ok: false, message: 'Network error.' }), {
      tone: 'err',
      text: 'Failed',
      detail: 'Network error.'
    });
    assert.equal(connectionStatus(false, { ok: true, message: '' }).text, 'Paused');
  });

  it('notes custom headers and a proxy', () => {
    assert.deepEqual(connectionMeta({}), []);
    assert.deepEqual(
      connectionMeta({ proxyUrl: 'http://p', headers: [{ name: 'x-a', value: '1' }] }),
      ['1 header', 'Proxy']
    );
  });

  it('marks a provider only when something is wrong', () => {
    const card = (connections: never[], totalCount: number, allDisabled = false) => ({
      connections,
      stats: { totalCount, allDisabled, connectedCount: 0, disabledCount: 0 }
    });
    const failed = { a: { ok: false, message: 'x' } };
    assert.equal(providerProblem(card([conn('a')], 1), {}), null);
    assert.deepEqual(providerProblem(card([conn('a')], 1), failed), { tone: 'err', text: '1 error' });
    assert.equal(providerProblem(card([], 0), {})?.text, 'Setup needed');
    assert.equal(providerProblem(card([conn('a', false)], 1, true), failed)?.text, 'Paused');
  });

  it('gives a provider with no problem a status text', () => {
    const card = { connections: [conn('a')] };
    assert.equal(providerHealth(card, {}), 'Not tested');
    assert.equal(providerHealth(card, { a: { ok: true, message: '' } }), 'Healthy');
  });

  it('labels a provider row with its host or node prefix', () => {
    const base = { kind: 'builtin' as const, prefix: '', defaultBaseUrl: 'https://api.openai.com/v1' };
    assert.equal(providerHostLabel({ ...base, connections: [] }), 'api.openai.com');
    assert.equal(
      providerHostLabel({ ...base, connections: [conn('a', true, { baseUrl: 'http://gw:8080/v1' })] }),
      'gw:8080'
    );
    assert.equal(
      providerHostLabel({ ...base, kind: 'custom', prefix: 'vllm', connections: [] }),
      'node · vllm/'
    );
  });
});
