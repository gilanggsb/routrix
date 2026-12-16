import { describe, it } from 'node:test';
import assert from 'node:assert/strict';

import {
  addDropped,
  CONSOLE_LOG_CLIENT_CAP,
  emptyLogBuffer,
  extractLogEntries,
  filterEntries,
  ingestEntries,
  mergeEntries,
  parseDroppedCount,
  parseLogFrame,
  resumeBuffer,
  type LogEntry
} from '../src/features/console-log/logic/console-log.ts';

function row(seq: number, extra: Partial<LogEntry> = {}): LogEntry {
  return { seq, ts: '2026-01-01T00:00:00Z', level: 'info', source: 'gateway', message: `m${seq}`, ...extra };
}

import {
  entryMetaParts,
  formatEntriesText,
  formatLogTime,
  isScrolledToBottom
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

  it('builds metadata parts and copy text', () => {
    const entry = row(1, {
      request_id: 'req-1',
      provider: 'openai',
      model: 'gpt',
      status: 200,
      duration_ms: 42
    });
    assert.deepEqual(entryMetaParts(entry), ['openai/gpt', 'status 200', '42ms']);
    assert.deepEqual(entryMetaParts(row(2)), []);
    const text = formatEntriesText([entry, row(2)]);
    const lines = text.split('\n');
    assert.equal(lines.length, 2);
    assert.ok(/INFO gateway m1 \(openai\/gpt, status 200, 42ms\) \[req-1\]$/.test(lines[0]));
    assert.ok(/INFO gateway m2$/.test(lines[1]));
  });
});
