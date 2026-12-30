import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import {
  buildChatCompletionRequest,
  dealiasText,
  extractRoutrixEvent,
  extractRoutrixMeta,
  sendGatewayChatAction,
  truncateLabel
} from '../src/features/dashboard/logic/chat.ts';
import {
  buildChatUsageAccessPatch,
  buildSettingsPatch,
  extractChatUsageAccess
} from '../src/features/settings/logic/settings-pure.ts';

const sse = (data: unknown) => `data: ${typeof data === 'string' ? data : JSON.stringify(data)}\n\n`;

function streamResponse(chunks: string[], headers: Record<string, string> = {}) {
  const queue = [...chunks];
  const body = new ReadableStream<Uint8Array>({
    pull(controller) {
      const next = queue.shift();
      if (next !== undefined) controller.enqueue(new TextEncoder().encode(next));
      else controller.close();
    }
  });
  return new Response(body, { headers: { 'content-type': 'text/event-stream', ...headers } });
}

const payload = { model: 'fast', messages: [{ role: 'user' as const, content: 'hi' }], stream: true };

describe('chat usage tool', () => {
  it('buildChatCompletionRequest includes attachUsage only when attached', () => {
    const plain = buildChatCompletionRequest('fast', 'hi');
    assert.ok(plain && !('attachUsage' in plain));
    const off = buildChatCompletionRequest('fast', 'hi', '', [], true, '', false);
    assert.ok(off && !('attachUsage' in off));
    const on = buildChatCompletionRequest('fast', 'hi', '', [], true, '', true);
    assert.equal(on?.attachUsage, true);
  });

  it('dealiasText replaces key_A with name, leaves unknown aliases', () => {
    const entries: [string, string][] = [
      ['key_A', 'Work key'],
      ['conn_A', 'OpenAI $1']
    ];
    assert.equal(dealiasText('key_A used conn_A, not key_B or key_AA.', entries), 'Work key used OpenAI $1, not key_B or key_AA.');
    assert.equal(dealiasText('```\nkey_A\n```', entries), '```\nWork key\n```');
    assert.equal(dealiasText('key_A', undefined), 'key_A');
    assert.equal(dealiasText('key_A', []), 'key_A');
  });

  it('truncateLabel shortens long names', () => {
    assert.equal(truncateLabel('short'), 'short');
    assert.equal(Array.from(truncateLabel('x'.repeat(100))).length, 32);
  });

  it('extractRoutrixEvent parses tool, aliases, and notice frames', () => {
    assert.deepEqual(extractRoutrixEvent(JSON.stringify({ routrix: { type: 'tool', name: 'usage_stats', status: 'running' } })), {
      type: 'tool',
      name: 'usage_stats',
      status: 'running'
    });
    assert.deepEqual(extractRoutrixEvent(JSON.stringify({ routrix: { type: 'aliases', entries: [['key_A', 'Work'], ['bad']] } })), {
      type: 'aliases',
      entries: [['key_A', 'Work']]
    });
    assert.deepEqual(extractRoutrixEvent(JSON.stringify({ routrix: { type: 'notice', text: 'cap' } })), { type: 'notice', text: 'cap' });
    assert.equal(extractRoutrixEvent(JSON.stringify({ routrix: { type: 'tool', name: 'x', status: 'weird' } })), null);
    assert.equal(extractRoutrixEvent(JSON.stringify({ choices: [] })), null);
    assert.equal(extractRoutrixEvent('[DONE]'), null);
  });

  it('readChatStream parses tool and aliases events', async () => {
    const outcome = await sendGatewayChatAction(payload, undefined, {
      mutate: async () => ({
        kind: 'response',
        response: streamResponse([
          sse({ routrix: { type: 'tool', name: 'usage_stats', status: 'running' } }),
          sse({ routrix: { type: 'tool', name: 'usage_stats', status: 'done' } }),
          sse({ routrix: { type: 'aliases', entries: [['key_A', 'Work key']] } }),
          sse({ routrix: { type: 'notice', text: 'Stopped after 4 tool rounds.' } }),
          sse({ choices: [{ delta: { content: 'key_A is busy' }, finish_reason: 'stop' }] }),
          sse('[DONE]')
        ])
      })
    });
    assert.equal(outcome.kind, 'ok');
    if (outcome.kind !== 'ok') return;
    assert.equal(outcome.content, 'key_A is busy');
    assert.deepEqual(outcome.meta, {
      tools: [{ name: 'usage_stats', status: 'done' }],
      aliases: [['key_A', 'Work key']],
      notices: ['Stopped after 4 tool rounds.']
    });
  });

  it('plain streams carry no meta', async () => {
    const outcome = await sendGatewayChatAction(payload, undefined, {
      mutate: async () => ({
        kind: 'response',
        response: streamResponse([sse({ choices: [{ delta: { content: 'hi' }, finish_reason: 'stop' }] }), sse('[DONE]')])
      })
    });
    assert.equal(outcome.kind === 'ok' && 'meta' in outcome, false);
  });

  it('unsupported header adds a notice on stream and JSON replies', async () => {
    const streamed = await sendGatewayChatAction(payload, undefined, {
      mutate: async () => ({
        kind: 'response',
        response: streamResponse(
          [sse({ choices: [{ delta: { content: 'hi' }, finish_reason: 'stop' }] }), sse('[DONE]')],
          { 'x-routrix-usage-tools': 'unsupported' }
        )
      })
    });
    assert.equal(streamed.kind === 'ok' && streamed.meta?.notices?.length, 1);

    const json = await sendGatewayChatAction({ ...payload, stream: false }, undefined, {
      mutate: async () => ({
        kind: 'response',
        response: new Response(
          JSON.stringify({
            choices: [{ message: { content: 'ok' } }],
            routrix: { aliases: [['key_A', 'Work']], notices: [] }
          }),
          { headers: { 'content-type': 'application/json', 'x-routrix-usage-tools': 'unsupported' } }
        )
      })
    });
    assert.equal(json.kind === 'ok' && json.meta?.notices?.length, 1);
    assert.deepEqual(json.kind === 'ok' && json.meta?.aliases, [['key_A', 'Work']]);
  });

  it('extractRoutrixMeta reads non-streaming aliases and notices', () => {
    assert.deepEqual(extractRoutrixMeta({ routrix: { aliases: [['key_A', 'W']], notices: ['n'] } }), {
      aliases: [['key_A', 'W']],
      notices: ['n']
    });
    assert.deepEqual(extractRoutrixMeta({}), { aliases: [], notices: [] });
  });

  it('settings opt-in defaults off and patches the key', () => {
    assert.equal(extractChatUsageAccess({}), false);
    assert.equal(extractChatUsageAccess({ chatUsageAccess: 'yes' }), false);
    assert.equal(extractChatUsageAccess({ chatUsageAccess: true }), true);
    assert.deepEqual(buildChatUsageAccessPatch(true), { chatUsageAccess: true });
  });

  it('a stale Advanced JSON save does not reset the usage opt-in', () => {
    const patch = buildSettingsPatch(
      {
        fallbackStrategy: 'fallback',
        upstreamHandshakeTimeoutSecs: 60,
        upstreamIdleTimeoutSecs: 120
      },
      '{"chatUsageAccess":false,"requireApiKey":true}'
    );
    assert.deepEqual(patch, {
      ok: true,
      value: {
        requireApiKey: true,
        fallbackStrategy: 'fallback',
        upstreamHandshakeTimeoutSecs: 60,
        upstreamIdleTimeoutSecs: 120
      }
    });
  });
});
