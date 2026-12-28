import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  buildApprovalResend,
  buildChatCompletionRequest,
  extractRoutrixEvent,
  extractRoutrixMeta,
  pendingApproval,
  sendGatewayChatAction,
  type ChatCompletionRequest,
  type ChatTurn
} from '../src/features/dashboard/logic/chat.ts';

const approval = { requestRef: 'req_abc', token: 't.1.n.a', provider: 'openai', status: 429 };
const frame = { routrix: { type: 'approval', ...approval } };
const sse = (data: unknown) => `data: ${typeof data === 'string' ? data : JSON.stringify(data)}\n\n`;
const request = buildChatCompletionRequest('fast', 'why?', '', [], true, '', true)!;

describe('chat usage approval', () => {
  it('approval frame shows buttons', async () => {
    const outcome = await sendGatewayChatAction(request, undefined, {
      mutate: async () => ({
        kind: 'response',
        response: new Response(sse(frame) + sse('[DONE]'), {
          headers: { 'content-type': 'text/event-stream' }
        })
      })
    });
    assert.equal(outcome.kind, 'ok');
    if (outcome.kind !== 'ok') return;
    assert.deepEqual(outcome.meta?.approval, approval);
    const turns: ChatTurn[] = [
      { role: 'user', content: 'why?' },
      { role: 'assistant', content: outcome.content, ...outcome.meta }
    ];
    assert.deepEqual(pendingApproval(turns), approval);
    // Only the latest reply can still be answered.
    assert.equal(pendingApproval([...turns, { role: 'assistant', content: 'later' }]), null);
    assert.equal(pendingApproval([]), null);
  });

  it('reads the approval of a non-streaming reply and ignores bad frames', () => {
    assert.deepEqual(extractRoutrixMeta({ routrix: { approval } }).approval, approval);
    assert.equal(extractRoutrixEvent(JSON.stringify({ routrix: { type: 'approval' } })), null);
    assert.deepEqual(extractRoutrixEvent(JSON.stringify(frame)), { type: 'approval', ...approval });
  });

  it('approve resends with token', async () => {
    for (const allow of [true, false]) {
      let sent: ChatCompletionRequest | null = null;
      await sendGatewayChatAction(buildApprovalResend(request, approval.token, allow), undefined, {
        mutate: async (_path, _method, body) => {
          sent = body as ChatCompletionRequest;
          return { kind: 'response', response: new Response('{}', { status: 500 }) };
        }
      });
      assert.deepEqual(sent, { ...request, approveError: { token: approval.token, allow } });
    }
  });
});
