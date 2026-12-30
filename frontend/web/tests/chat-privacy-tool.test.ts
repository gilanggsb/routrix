import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  buildApprovalResend,
  buildChatCompletionRequest,
  extractRoutrixEvent,
  extractRoutrixMeta,
  loadChatToolAccess,
  readingSource,
  sendGatewayChatAction,
  type ChatCompletionRequest
} from '../src/features/dashboard/logic/chat.ts';

const approval = {
  kind: 'privacy' as const,
  token: 't.1.n.a',
  changes: [{ field: 'mode', before: 'block', after: 'redact', weakens: true }],
  weakens: true
};
const sse = (data: unknown) => `data: ${typeof data === 'string' ? data : JSON.stringify(data)}\n\n`;
const tool = (name: string, status: string, source?: string) =>
  sse({ routrix: { type: 'tool', name, status, ...(source ? { source } : {}) } });
const request = buildChatCompletionRequest('fast', 'relax it', '', [], true, '', false, true)!;

describe('chat privacy tool', () => {
  it('buildChatCompletionRequest includes attachPrivacy only when attached', () => {
    assert.equal(request.attachPrivacy, true);
    assert.ok(!('attachUsage' in request));
    const plain = buildChatCompletionRequest('fast', 'hi');
    assert.ok(plain && !('attachPrivacy' in plain));
  });

  it('loads the privacy opt-in, off unless it is true', async () => {
    const realFetch = globalThis.fetch;
    try {
      for (const [stored, expected] of [[true, true], ['yes', false], [undefined, false]]) {
        globalThis.fetch = (async () =>
          new Response(JSON.stringify({ chatPrivacyAccess: stored }), {
            headers: { 'content-type': 'application/json' }
          })) as typeof fetch;
        assert.deepEqual(await loadChatToolAccess(), { usage: false, privacy: expected });
      }
    } finally {
      globalThis.fetch = realFetch;
    }
  });

  it('keeps the privacy source of a stream and leaves usage runs unmarked', async () => {
    const outcome = await sendGatewayChatAction(request, undefined, {
      mutate: async () => ({
        kind: 'response',
        response: new Response(
          tool('usage_stats', 'running') +
            tool('usage_stats', 'done') +
            tool('privacy_settings', 'running', 'privacy') +
            tool('privacy_settings', 'done', 'privacy') +
            sse({ routrix: { type: 'approval', ...approval } }) +
            sse('[DONE]'),
          { headers: { 'content-type': 'text/event-stream' } }
        )
      })
    });
    assert.equal(outcome.kind, 'ok');
    if (outcome.kind !== 'ok') return;
    assert.deepEqual(outcome.meta, {
      tools: [
        { name: 'usage_stats', status: 'done' },
        { name: 'privacy_settings', status: 'done', source: 'privacy' }
      ],
      approval
    });
  });

  it('reads the approval of a non-streaming reply and rejects an unreadable diff', () => {
    assert.deepEqual(extractRoutrixMeta({ routrix: { approval } }).approval, approval);
    for (const changes of [undefined, [], [...approval.changes, { field: 'mode' }]]) {
      const frame = { routrix: { type: 'approval', ...approval, changes } };
      assert.equal(extractRoutrixEvent(JSON.stringify(frame)), null);
    }
    assert.equal(
      extractRoutrixEvent(JSON.stringify({ routrix: { type: 'approval', ...approval, token: '' } })),
      null
    );
  });

  it('Allow and Deny resend approvePrivacy with the same history', async () => {
    for (const allow of [true, false]) {
      let sent: ChatCompletionRequest | null = null;
      const resend = buildApprovalResend(request, approval.token, allow, approval.kind);
      await sendGatewayChatAction(resend, undefined, {
        mutate: async (_path, _method, body) => {
          sent = body as ChatCompletionRequest;
          return { kind: 'response', response: new Response('{}', { status: 500 }) };
        }
      });
      assert.deepEqual(sent, { ...request, approvePrivacy: { token: approval.token, allow } });
    }
  });

  it('names what a pending request is reading', () => {
    assert.equal(readingSource([], true, true), 'usage');
    assert.equal(readingSource([], false, true), 'privacy');
    assert.equal(readingSource([], false, false), null);
    assert.equal(readingSource([{ status: 'running', source: 'privacy' }], true, true), 'privacy');
    assert.equal(readingSource([{ status: 'running' }], false, false), 'usage');
    assert.equal(readingSource([{ status: 'done', source: 'privacy' }], false, true), null);
  });
});
