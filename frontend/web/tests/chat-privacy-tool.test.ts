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
import { parsePrivacyApproval } from '../src/features/dashboard/logic/chat-privacy-pure.ts';
import { renderCard } from './privacy-card-render.ts';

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

const rule = {
  keywords: ['npwp', 'tax id'],
  regex: '\\d{2}\\.\\d{3}\\.\\d{3}',
  category: 'nik',
  samples: [
    { text: 'npwp 12.345.678', expected: true, matched: true },
    { text: 'order 42', expected: false, matched: false }
  ]
};
const added = {
  field: 'customRules.npwp',
  before: 'absent',
  after: 'enabled',
  weakens: false,
  rule
};
const removed = {
  ...added,
  before: 'enabled',
  after: 'removed',
  weakens: true,
  rule: { ...rule, samples: [] }
};
const ruleFrame = (change: unknown) => ({ token: 't.1.n.a', changes: [change], weakens: false });
const cardOf = (change: unknown) => {
  const parsed = parsePrivacyApproval(ruleFrame(change));
  assert.ok(parsed);
  return renderCard(parsed);
};
const row = (text: string, should: string, matched: string) =>
  `<tr><td class="privacy-sample-text">${text}</td><td>${should}</td><td>${matched}</td></tr>`;

describe('privacy approval card rules', () => {
  it('renders rule change with samples', () => {
    const html = cardOf(added);
    assert.ok(html.includes('<code>customRules.npwp</code>: absent -> enabled'));
    assert.ok(html.includes('Category: <code>nik</code>. The action follows this category.'));
    assert.ok(html.includes('<code>npwp</code>, <code>tax id</code>'));
    assert.ok(html.includes(`<code class="privacy-regex">${rule.regex}</code>`));
    for (const heading of ['Text', 'Should match', 'Matched']) {
      assert.ok(html.includes(`<th scope="col">${heading}</th>`), heading);
    }
    assert.ok(html.includes(row('npwp 12.345.678', 'yes', 'yes')));
    assert.ok(html.includes(row('order 42', 'no', 'no')));
    assert.ok(!html.includes('role="alert"'));
  });

  it('remove rule shows weakens warning', () => {
    const html = cardOf(removed);
    assert.ok(html.includes('enabled -> removed (weaker)'));
    assert.ok(html.includes('role="alert"'));
    assert.ok(html.includes(`<code class="privacy-regex">${rule.regex}</code>`));
    assert.ok(!html.includes('<table'), 'a rule without samples has no table');
  });

  it('renders a frame without a rule as before', () => {
    assert.equal(
      renderCard(approval),
      '<div class="usage-approval" role="group" aria-label="Privacy change request">' +
        '<p class="usage-approval-title">Change privacy settings?</p> ' +
        '<ul class="privacy-changes"><li class="usage-tool-error">' +
        '<code>mode</code>: block -> redact (weaker)</li></ul> ' +
        '<p class="reply-note usage-tool-error" role="alert">' +
        'Warning: this change weakens your privacy protection.</p> ' +
        '<div class="usage-approval-actions">' +
        '<button type="button" class="rx-btn secondary small usage-share"> Allow</button> ' +
        '<button type="button" class="rx-btn secondary small"> Deny</button></div></div>'
    );
  });

  it('escapes markup in rule text', () => {
    const evil = '<img src=x onerror=alert(1)>';
    const html = cardOf({
      ...added,
      rule: {
        keywords: [evil],
        regex: evil,
        category: evil,
        samples: [{ text: evil, expected: true, matched: true }]
      }
    });
    assert.ok(!html.includes('<img'));
    assert.equal(html.split('&lt;img').length - 1, 4);
  });

  it('rejects the whole diff when a rule is unreadable', () => {
    const broken = [
      null,
      'npwp',
      { ...rule, keywords: 'npwp' },
      { ...rule, keywords: [1] },
      { ...rule, regex: undefined },
      { ...rule, category: 3 },
      { ...rule, samples: undefined },
      { ...rule, samples: [null] },
      { ...rule, samples: [{ text: 'a', expected: 'yes', matched: true }] },
      { ...rule, samples: [{ text: 'a', expected: true }] }
    ];
    for (const value of broken) {
      const frame = ruleFrame({ ...added, rule: value });
      assert.equal(parsePrivacyApproval(frame), null, JSON.stringify(value));
    }
  });
});
