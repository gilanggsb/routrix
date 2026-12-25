import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import {
  addDropped,
  API_KEY_FILTER_ALL,
  API_KEY_FILTER_NONE,
  collectApiKeyNames,
  CONSOLE_LOG_CLIENT_CAP,
  emptyLogBuffer,
  extractEntryContext,
  extractLogEntries,
  filterEntries,
  ingestEntries,
  mergeEntries,
  parseDroppedCount,
  parseLogEntry,
  parseLogFrame,
  resumeBuffer,
  type LogEntry
} from '../src/features/console-log/logic/console-log.ts';

function row(seq: number, extra: Partial<LogEntry> = {}): LogEntry {
  return { seq, ts: '2026-01-01T00:00:00Z', level: 'info', source: 'gateway', message: `m${seq}`, ...extra };
}

import {
  buildTimeline,
  displayRequestedModel,
  pickFocusTarget,
  formatOffset,
  entryMetaChips,
  formatDuration,
  nodeLabel,
  shortProviderId,
  formatEntriesText,
  formatLogTime,
  isScrolledToBottom,
  pickConsoleError,
  dismissConsoleError
} from '../src/features/console-log/logic/console-log-view.ts';

describe('console log client logic', () => {
  it('dedupes by seq and keeps ascending order', () => {
    const merged = mergeEntries([row(1), row(2)], [row(2), row(3), row(1)]);
    assert.deepEqual(merged.map((e) => e.seq), [1, 2, 3]);
  });

  it('caps at 500 keeping the newest rows', () => {
    const many = Array.from({ length: 600 }, (_, i) => row(i + 1));
    const merged = mergeEntries([], many);
    assert.equal(merged.length, CONSOLE_LOG_CLIENT_CAP);
    assert.equal(merged[0].seq, 101);
    assert.equal(merged[merged.length - 1].seq, 600);
  });

  it('filters by level, search, and request_id', () => {
    const entries = [
      row(1, { level: 'error', message: 'upstream failed', request_id: 'r1' }),
      row(2, { level: 'info', message: 'ok', request_id: 'r2', provider: 'openai' }),
      row(3, { level: 'warn', message: 'slow', request_id: 'r1' })
    ];
    const base = { level: 'all' as const, search: '', requestId: '' };
    assert.equal(filterEntries(entries, base).length, 3);
    assert.deepEqual(filterEntries(entries, { ...base, level: 'error' }).map((e) => e.seq), [1]);
    assert.deepEqual(filterEntries(entries, { ...base, search: 'UPSTREAM' }).map((e) => e.seq), [1]);
    assert.deepEqual(filterEntries(entries, { ...base, search: 'openai' }).map((e) => e.seq), [2]);
    assert.deepEqual(filterEntries(entries, { ...base, requestId: 'r1' }).map((e) => e.seq), [1, 3]);
    assert.deepEqual(
      filterEntries(entries, { level: 'warn', search: '', requestId: 'r1' }).map((e) => e.seq),
      [3]
    );
  });

  it('buffers while paused and merges on resume without loss', () => {
    let buf = ingestEntries(emptyLogBuffer(), [row(1), row(2)], false);
    buf = ingestEntries(buf, [row(3), row(4), row(3)], true);
    assert.deepEqual(buf.entries.map((e) => e.seq), [1, 2]);
    assert.deepEqual(buf.pending.map((e) => e.seq), [3, 4]);
    buf = resumeBuffer(buf);
    assert.deepEqual(buf.entries.map((e) => e.seq), [1, 2, 3, 4]);
    assert.equal(buf.pending.length, 0);
  });

  it('accumulates the dropped counter and ignores non-positive counts', () => {
    let buf = addDropped(emptyLogBuffer(), 3);
    buf = addDropped(buf, 2);
    buf = addDropped(buf, 0);
    assert.equal(buf.dropped, 5);
    assert.equal(parseDroppedCount('{"count": 7}'), 7);
    assert.equal(parseDroppedCount('nope'), 0);
  });

  it('parses snapshot arrays and single entries, skipping malformed rows', () => {
    assert.equal(parseLogFrame(JSON.stringify([row(1), { bad: true }, row(2)])).length, 2);
    assert.deepEqual(
      parseLogFrame(JSON.stringify({ entries: [row(1), row(2)] })).map((e) => e.seq),
      [1, 2]
    );
    assert.deepEqual(extractLogEntries({ entries: [row(3), { bad: true }] }).map((e) => e.seq), [3]);
    assert.deepEqual(extractLogEntries({ entries: [] }), []);
    assert.equal(parseLogFrame(JSON.stringify(row(5)))[0].seq, 5);
    assert.deepEqual(parseLogFrame('not json'), []);
  });
});

describe('console log view helpers', () => {
  it('detects bottom with tolerance', () => {
    assert.equal(isScrolledToBottom({ scrollTop: 900, scrollHeight: 1000, clientHeight: 100 }), true);
    assert.equal(isScrolledToBottom({ scrollTop: 880, scrollHeight: 1000, clientHeight: 100 }), true);
    assert.equal(isScrolledToBottom({ scrollTop: 500, scrollHeight: 1000, clientHeight: 100 }), false);
  });

  it('formats time and falls back on bad input', () => {
    assert.ok(/^\d{2}:\d{2}:\d{2}$/.test(formatLogTime('2026-01-01T10:20:30Z')));
    assert.equal(formatLogTime('nope'), '--:--:--');
  });

  it('builds chips without the full id and a short copy format', () => {
    const full = 'openai-compatible-chat-6edf9186-ae55-469f-9e5f-02a25f0b3f0b';
    const entry = row(1, {
      message: '200 · 1.5s',
      request_id: 'req-1',
      provider: full,
      provider_name: 'ontoken',
      model: 'gpt',
      status: 200,
      duration_ms: 1516
    });
    const chips = entryMetaChips(entry);
    assert.deepEqual(chips.map((c) => c.text), ['ontoken', 'gpt']);
    assert.equal(chips[0].title, full);
    assert.deepEqual(entryMetaChips(row(2)), []);
    const lines = formatEntriesText([entry, row(2)]).split('\n');
    assert.equal(lines.length, 2);
    assert.ok(/INFO {2}gateway {2}200 · 1\.5s {2}ontoken · gpt {2}\[req-1\]$/.test(lines[0]));
    assert.ok(!lines[0].includes(full));
    assert.ok(/INFO {2}gateway {2}m2$/.test(lines[1]));
  });

  it('shows status and duration chips when the message lacks them', () => {
    const chips = entryMetaChips(row(1, { message: 'boom', status: 502, duration_ms: 949 }));
    assert.deepEqual(chips.map((c) => [c.text, c.tone]), [['502', 'error'], ['949ms', undefined]]);
    assert.equal(formatDuration(1516), '1.5s');
  });

  it('falls back to the short id when provider_name is empty', () => {
    const full = 'openai-compatible-chat-6edf9186-ae55-469f-9e5f-02a25f0b3f0b';
    const entry = row(1, { message: 'x', provider: full, provider_name: '  ', model: 'm' });
    assert.equal(shortProviderId(full), '6edf9186');
    assert.equal(shortProviderId('openai'), 'openai');
    assert.equal(nodeLabel(entry), '6edf9186');
    const chips = entryMetaChips(entry);
    assert.equal(chips[0].text, '6edf9186');
    assert.equal(chips[0].title, full);
    assert.ok(!formatEntriesText([entry]).includes(full));
  });

  it('search matches node name and model but not the filter regression', () => {
    const e = row(1, { provider: 'p-1', provider_name: 'Ontoken', model: 'deepseek' });
    const f = { level: 'all' as const, requestId: '' };
    assert.equal(filterEntries([e], { ...f, search: 'ontoken' }).length, 1);
    assert.equal(filterEntries([e], { ...f, search: 'deepseek' }).length, 1);
    assert.equal(filterEntries([e], { ...f, search: 'zzz' }).length, 0);
  });
});

describe('detail modal logic', () => {
  it('parses detail and treats missing detail as null', () => {
    const [withDetail] = extractLogEntries([{ seq: 1, level: 'error', message: 'x', detail: 'boom' }]);
    assert.equal(withDetail.detail, 'boom');
    const [without] = extractLogEntries([{ seq: 2, level: 'info', message: 'x' }]);
    assert.equal(without.detail, null);
  });

  it('formats offsets', () => {
    assert.equal(formatOffset(0), '+0ms');
    assert.equal(formatOffset(949), '+949ms');
    assert.equal(formatOffset(1500), '+1.5s');
    assert.equal(formatOffset(-5), '+0ms');
  });

  it('builds a timeline by request_id sorted by seq with offsets', () => {
    const a = row(3, { request_id: 'r1', ts: '2026-01-01T00:00:00.000Z' });
    const b = row(5, { request_id: 'r1', ts: '2026-01-01T00:00:00.949Z' });
    const other = row(4, { request_id: 'r2' });
    const items = buildTimeline([b, other, a], b);
    assert.deepEqual(
      items.map((i) => [i.seq, i.offset, i.selected]),
      [
        [3, '+0ms', false],
        [5, '+949ms', true]
      ]
    );
  });

  it('timeline for an entry without request_id is just itself', () => {
    const e = row(7);
    const items = buildTimeline([e, row(8)], e);
    assert.equal(items.length, 1);
    assert.equal(items[0].offset, '+0ms');
    assert.equal(items[0].selected, true);
  });

});

describe('requested model and focus target', () => {
  it('parses requested_model and requestedModel, empty becomes null', () => {
    const base = { seq: 1, level: 'info', message: 'm' };
    assert.equal(parseLogFrame(JSON.stringify({ ...base, requested_model: 'ont/deepseek-v4-pro-0813' }))[0].requested_model, 'ont/deepseek-v4-pro-0813');
    assert.equal(parseLogFrame(JSON.stringify({ ...base, requestedModel: 'combo-a' }))[0].requested_model, 'combo-a');
    assert.equal(parseLogFrame(JSON.stringify({ ...base, requested_model: '' }))[0].requested_model, null);
    assert.equal(parseLogFrame(JSON.stringify(base))[0].requested_model, null);
  });

  it('displayRequestedModel hides empty values', () => {
    assert.equal(displayRequestedModel(row(1, { requested_model: ' alias ' })), 'alias');
    assert.equal(displayRequestedModel(row(1, { requested_model: '  ' })), null);
    assert.equal(displayRequestedModel(row(1)), null);
  });

  it('pickFocusTarget prefers trigger, then chip, then toolbar', () => {
    assert.equal(pickFocusTarget(2, [1, 2, 3], true), 'trigger');
    assert.equal(pickFocusTarget(2, [1, 3], true), 'chip');
    assert.equal(pickFocusTarget(2, [1, 3], false), 'toolbar');
    assert.equal(pickFocusTarget(null, [1], false), 'toolbar');
  });
});

describe('API key filter, parsing, context, and HTML safety', () => {
  it('parseLogEntry keeps api_key_name and drops unknown fields', () => {
    const parsed = parseLogEntry({
      seq: 10,
      ts: '2026-12-17T00:00:00Z',
      level: 'error',
      source: 'gateway',
      message: 'failed',
      request_id: 'req-42',
      api_key_name: 'mac-host',
      secret: 'sk-should-drop',
      key_hash: 'hash-should-drop',
      extra_field: 123
    });
    assert.ok(parsed);
    assert.equal(parsed.api_key_name, 'mac-host');
    assert.equal('secret' in parsed, false);
    assert.equal('key_hash' in parsed, false);
    assert.equal('extra_field' in parsed, false);

    const blank = parseLogEntry({
      seq: 11,
      level: 'info',
      message: 'ok',
      api_key_name: '   '
    });
    assert.equal(blank?.api_key_name, null);
  });

  it('filterEntries filters by API key alone and combined with level and request_id', () => {
    const entries = [
      row(1, { level: 'error', request_id: 'r1', api_key_name: 'mac-host' }),
      row(2, { level: 'info', request_id: 'r1', api_key_name: 'mac-host' }),
      row(3, { level: 'error', request_id: 'r2', api_key_name: 'ci-bot' }),
      row(4, { level: 'warn', request_id: 'r3', api_key_name: null }),
      row(5, { level: 'info', request_id: 'r4' })
    ];
    const base = { level: 'all' as const, search: '', requestId: '', apiKey: API_KEY_FILTER_ALL };

    assert.deepEqual(
      filterEntries(entries, { ...base, apiKey: 'mac-host' }).map((e) => e.seq),
      [1, 2]
    );
    assert.deepEqual(
      filterEntries(entries, { ...base, apiKey: 'mac-host', level: 'error' }).map((e) => e.seq),
      [1]
    );
    assert.deepEqual(
      filterEntries(entries, { ...base, apiKey: 'ci-bot', level: 'error', requestId: 'r2' }).map(
        (e) => e.seq
      ),
      [3]
    );
    assert.deepEqual(
      filterEntries(entries, { ...base, apiKey: 'ci-bot', requestId: 'r1' }).map((e) => e.seq),
      []
    );
  });

  it('No key filter matches only entries without an api_key_name', () => {
    const entries = [
      row(1, { api_key_name: 'mac-host' }),
      row(2, { api_key_name: null }),
      row(3, { api_key_name: undefined }),
      row(4, { api_key_name: '   ' })
    ];
    const filtered = filterEntries(entries, {
      level: 'all',
      search: '',
      requestId: '',
      apiKey: API_KEY_FILTER_NONE
    });
    assert.deepEqual(
      filtered.map((e) => e.seq),
      [2, 3, 4]
    );
  });

  it('filter on a missing key returns zero rows and is absent from collected names', () => {
    const entries = [row(1, { api_key_name: 'active-key' }), row(2, { api_key_name: null })];
    assert.deepEqual(collectApiKeyNames(entries), ['active-key']);
    const filtered = filterEntries(entries, {
      level: 'all',
      search: '',
      requestId: '',
      apiKey: 'evicted-key'
    });
    assert.deepEqual(filtered, []);
  });

  it('search also matches api_key_name case-insensitively', () => {
    const entries = [
      row(1, { api_key_name: 'Prod-MacBook' }),
      row(2, { api_key_name: 'ci-runner' }),
      row(3, { api_key_name: null })
    ];
    const filtered = filterEntries(entries, {
      level: 'all',
      search: 'macbook',
      requestId: '',
      apiKey: API_KEY_FILTER_ALL
    });
    assert.deepEqual(
      filtered.map((e) => e.seq),
      [1]
    );
  });

  it('reads operation and category from structured fields, not the message', () => {
    const usage = extractEntryContext(
      row(1, { source: 'usage', operation: 'usage_stats', category: 'db_query_failed' })
    );
    assert.deepEqual(usage, { operation: 'usage_stats', category: 'db_query_failed' });

    const parsed = parseLogEntry({
      seq: 2,
      level: 'error',
      message: 'operation=ignored category=ignored',
      operation: '/api/usage/stats',
      category: 'internal_server_error'
    });
    assert.deepEqual(extractEntryContext(parsed!), {
      operation: '/api/usage/stats',
      category: 'internal_server_error'
    });

    const old = parseLogEntry({ seq: 3, level: 'info', message: 'operation=x category=y' });
    assert.deepEqual(extractEntryContext(old!), { operation: null, category: null });
  });

  it('keeps HTML-like key names as plain text and console-log UI never uses @html', async () => {
    const htmlName = '<img src=x onerror=alert(1)>';
    const parsed = parseLogEntry({
      seq: 99,
      level: 'info',
      message: 'ok',
      api_key_name: htmlName
    });
    assert.equal(parsed?.api_key_name, htmlName);
    assert.deepEqual(collectApiKeyNames(parsed ? [parsed] : []), [htmlName]);
    assert.deepEqual(
      filterEntries(parsed ? [parsed] : [], {
        level: 'all',
        search: '',
        requestId: '',
        apiKey: htmlName
      }).map((e) => e.seq),
      [99]
    );

    const fsSpecifier: string = 'node:fs/promises';
    const fs = (await import(fsSpecifier)) as {
      readFile(url: URL, encoding: string): Promise<string>;
    };
    const pageSrc = await fs.readFile(
      new URL('../src/features/console-log/ui/ConsoleLogPage.svelte', import.meta.url),
      'utf8'
    );
    const sheetSrc = await fs.readFile(
      new URL('../src/features/console-log/ui/RequestSheet.svelte', import.meta.url),
      'utf8'
    );
    const tableSrc = await fs.readFile(
      new URL('../src/features/console-log/ui/RequestTable.svelte', import.meta.url),
      'utf8'
    );
    assert.equal(pageSrc.includes('{@html'), false);
    assert.equal(tableSrc.includes('{@html'), false);
    assert.equal(sheetSrc.includes('{@html'), false);
    assert.ok(tableSrc.includes('{group.apiKey ||'));
    assert.ok(sheetSrc.includes('{detail.value}'));
  });
});

describe('console log error priority and targeted dismiss', () => {
  it('picks loadError over actionError and exposes actionError once loadError clears', () => {
    assert.equal(pickConsoleError('', ''), null);
    assert.deepEqual(pickConsoleError('load failed', ''), { source: 'load', message: 'load failed' });
    assert.deepEqual(pickConsoleError('load failed', 'clear failed'), {
      source: 'load',
      message: 'load failed'
    });
    assert.deepEqual(pickConsoleError('', 'clear failed'), {
      source: 'action',
      message: 'clear failed'
    });
  });

  it('dismisses only the matching source/message and preserves newer or secondary errors', () => {
    const both = { loadError: 'load failed', actionError: 'clear failed' };
    const afterLoadDismiss = dismissConsoleError(both, { source: 'load', message: 'load failed' });
    assert.deepEqual(afterLoadDismiss, { loadError: '', actionError: 'clear failed' });

    const afterStaleDismiss = dismissConsoleError(
      { loadError: 'newer load failed', actionError: '' },
      { source: 'load', message: 'load failed' }
    );
    assert.deepEqual(afterStaleDismiss, { loadError: 'newer load failed', actionError: '' });

    const afterActionDismiss = dismissConsoleError(afterLoadDismiss, {
      source: 'action',
      message: 'clear failed'
    });
    assert.deepEqual(afterActionDismiss, { loadError: '', actionError: '' });
  });
});

import {
  buildHistogram,
  filterGroups,
  groupRequests,
  parseQuery,
  systemEntries
} from '../src/features/console-log/logic/console-log-view.ts';

describe('request grouping, query, and histogram', () => {
  const entries = [
    row(1, { request_id: 'a', ts: '2026-01-01T00:00:00Z', message: 'start', model: 'gpt', api_key_name: 'k1' }),
    row(2, { request_id: 'b', ts: '2026-01-01T00:00:01Z', message: 'start b' }),
    row(3, { request_id: 'a', ts: '2026-01-01T00:00:02Z', message: 'done', status: 200, duration_ms: 949, level: 'warn', provider_name: 'node-1' }),
    row(4, { request_id: 'b', ts: '2026-01-01T00:00:03Z', message: 'bad gateway', status: 502, detail: 'upstream timeout', level: 'error' }),
    row(5, { message: 'boot' })
  ];

  it('merges lines by request_id, newest first, and sets summary fields', () => {
    const groups = groupRequests(entries);
    assert.deepEqual(groups.map((g) => g.id), ['b', 'a']);
    const a = groups[1];
    assert.deepEqual(a.lines.map((l) => l.seq), [1, 3]);
    assert.equal(a.status, 200);
    assert.equal(a.model, 'gpt');
    assert.equal(a.apiKey, 'k1');
    assert.equal(a.node, 'node-1');
    assert.equal(a.latencyMs, 949);
    assert.equal(a.title, 'done');
    assert.equal(a.worstLevel, 'warn');
    assert.equal(a.startedAt, '2026-01-01T00:00:00Z');
  });

  it('marks a request pending when no line has a status', () => {
    const [g] = groupRequests([row(1, { request_id: 'x' })]);
    assert.equal(g.status, null);
  });

  it('keeps lines without request_id in the system list only', () => {
    assert.equal(groupRequests(entries).some((g) => g.lines.some((l) => l.seq === 5)), false);
    assert.deepEqual(systemEntries(entries).map((e) => e.seq), [5]);
  });

  it('returns empty results for an empty buffer', () => {
    assert.deepEqual(groupRequests([]), []);
    assert.deepEqual(systemEntries([]), []);
    assert.deepEqual(buildHistogram([], 0), Array.from({ length: 30 }, () => ({ ok: 0, warn: 0, error: 0 })));
  });

  it('parses tokens and treats unknown keys as free text', () => {
    assert.deepEqual(parseQuery('status:5xx model:gpt hello foo:bar'), {
      tokens: [
        { key: 'status', value: '5xx' },
        { key: 'model', value: 'gpt' }
      ],
      free: 'hello foo:bar'
    });
    assert.deepEqual(parseQuery('  '), { tokens: [], free: '' });
  });

  it('filters by status class, exact status, key, level, and pending', () => {
    const groups = groupRequests([...entries, row(6, { request_id: 'p' })]);
    const ids = (q: string) => filterGroups(groups, parseQuery(q)).map((g) => g.id);
    assert.deepEqual(ids('status:5xx'), ['b']);
    assert.deepEqual(ids('status:200'), ['a']);
    assert.deepEqual(ids('status:pending'), ['p']);
    assert.deepEqual(ids('key:K1'), ['a']);
    assert.deepEqual(ids('level:error'), ['b']);
    assert.deepEqual(ids('status:2xx model:gpt'), ['a']);
  });

  it('matches free text against detail and status', () => {
    const groups = groupRequests(entries);
    assert.deepEqual(filterGroups(groups, parseQuery('upstream')).map((g) => g.id), ['b']);
    assert.deepEqual(filterGroups(groups, parseQuery('502')).map((g) => g.id), ['b']);
    assert.deepEqual(filterGroups(groups, parseQuery('nomatch')), []);
  });

  it('counts lines per level in time buckets', () => {
    const now = Date.parse('2026-01-01T00:00:04Z');
    const h = buildHistogram(entries, now, 4, 4000);
    assert.equal(h.length, 4);
    assert.deepEqual(h[0], { ok: 2, warn: 0, error: 0 });
    assert.deepEqual(h[3], { ok: 0, warn: 0, error: 1 });
    const total = h.reduce((n, b) => n + b.ok + b.warn + b.error, 0);
    assert.equal(total, 5);
    assert.equal(h.reduce((n, b) => n + b.warn, 0), 1);
  });

  it('keeps a fixed window: one line is one bar, old lines are skipped', () => {
    const now = Date.parse('2026-01-01T00:15:00Z');
    const h = buildHistogram(
      [
        row(1, { ts: '2026-01-01T00:14:59Z' }),
        row(2, { ts: '2025-12-31T23:59:00Z' }),
        row(3, { ts: 'not-a-date' })
      ],
      now
    );
    assert.equal(h.length, 30);
    assert.deepEqual(h[29], { ok: 1, warn: 0, error: 0 });
    assert.equal(h.reduce((n, b) => n + b.ok + b.warn + b.error, 0), 1);
  });
});

import {
  buildQuery,
  commitQueryInput,
  countPendingRequests,
  levelFromQuery,
  requestStatusTone
} from '../src/features/console-log/logic/console-log-page.ts';

describe('console log page logic', () => {
  it('commits key:value tokens on trailing space or Enter, not mid-typing', () => {
    assert.deepEqual(commitQueryInput('status:5', false), { tokens: [], rest: 'status:5' });
    assert.deepEqual(commitQueryInput('status:5xx ', false), {
      tokens: [{ key: 'status', value: '5xx' }],
      rest: ''
    });
    assert.deepEqual(commitQueryInput('key:prod boom', true), {
      tokens: [{ key: 'key', value: 'prod' }],
      rest: 'boom'
    });
  });

  it('builds one query from chips and typed text', () => {
    const query = buildQuery([{ key: 'status', value: '429' }], 'model:gpt retry');
    assert.deepEqual(query.tokens, [
      { key: 'status', value: '429' },
      { key: 'model', value: 'gpt' }
    ]);
    assert.equal(query.free, 'retry');
  });

  it('reads the level token and ignores invalid levels', () => {
    assert.equal(levelFromQuery(parseQuery('level:WARN')), 'warn');
    assert.equal(levelFromQuery(parseQuery('level:loud')), 'all');
    assert.equal(levelFromQuery(parseQuery('')), 'all');
  });

  it('counts only request ids that are not shown yet while paused', () => {
    const shown = [row(1, { request_id: 'a' })];
    const pending = [
      row(2, { request_id: 'a' }),
      row(3, { request_id: 'b' }),
      row(4, { request_id: 'b' }),
      row(5, {})
    ];
    assert.equal(countPendingRequests(shown, pending), 1);
    assert.equal(countPendingRequests([], []), 0);
  });

  it('maps status to a tone', () => {
    assert.equal(requestStatusTone(null), 'pending');
    assert.equal(requestStatusTone(200), 'ok');
    assert.equal(requestStatusTone(429), 'warn');
    assert.equal(requestStatusTone(502), 'error');
  });
});

import { requestSheet, systemSheet } from '../src/features/console-log/logic/console-log-sheet.ts';

describe('side sheet model', () => {
  const lines = [
    row(1, { request_id: 'c40e7aa1-0000', ts: '2026-01-01T00:00:00.000Z', message: 'received', api_key_name: 'prod-web', requested_model: 'auto:vision', category: 'image' }),
    row(2, {
      request_id: 'c40e7aa1-0000',
      ts: '2026-01-01T00:00:01.240Z',
      level: 'error',
      message: 'bad payload',
      status: 502,
      duration_ms: 1240,
      model: 'gemini',
      provider: 'node-a91f',
      provider_name: 'pool-b'
    })
  ];
  const [group] = groupRequests(lines);

  it('builds a request sheet with stats, details, timeline and raw JSON', () => {
    const sheet = requestSheet(group);
    assert.equal(sheet.tone, 'error');
    assert.equal(sheet.statusLabel, '502');
    assert.equal(sheet.title, 'bad payload');
    assert.ok(sheet.meta.endsWith('#c40e7aa1'));
    assert.deepEqual(sheet.stats, [
      { label: 'Latency', value: '1.2s' },
      { label: 'Model', value: 'gemini' },
      { label: 'Node', value: 'pool-b' }
    ]);
    assert.deepEqual(
      sheet.details.map((d) => [d.label, d.value]),
      [
        ['API key', 'prod-web'],
        ['Requested model', 'auto:vision'],
        ['Category', 'image'],
        ['Node ID', 'node-a91f']
      ]
    );
    assert.deepEqual(sheet.timeline.map((t) => t.offset), ['+0ms', '+1.2s']);
    assert.equal(JSON.parse(sheet.rawJson).length, 2);
    assert.equal(sheet.filterKey, 'prod-web');
  });

  it('shows pending and dashes for a request with no status or latency', () => {
    const [pending] = groupRequests([row(9, { request_id: 'p1' })]);
    const sheet = requestSheet(pending);
    assert.equal(sheet.tone, 'pending');
    assert.equal(sheet.statusLabel, 'pending');
    assert.equal(sheet.stats[0].value, '-');
    assert.equal(sheet.filterKey, null);
  });

  it('builds a single-line sheet for a system entry', () => {
    const sheet = systemSheet(row(5, { level: 'warn', message: 'boot' }));
    assert.equal(sheet.tone, 'warn');
    assert.equal(sheet.statusLabel, 'warn');
    assert.equal(sheet.timeline.length, 1);
    assert.equal(JSON.parse(sheet.rawJson).length, 1);
    assert.ok(!sheet.meta.includes('#'));
  });

  it('does not offer a key filter for names with whitespace', () => {
    const [spaced] = groupRequests([row(1, { request_id: 'r', api_key_name: 'my key' })]);
    assert.equal(requestSheet(spaced).filterKey, null);
  });
});
