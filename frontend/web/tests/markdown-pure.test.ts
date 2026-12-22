import assert from 'node:assert/strict';
import { describe, it } from 'node:test';

import {
  parseInline,
  parseMarkdown,
  sanitizeMarkdownUrl
} from '../src/features/dashboard/logic/markdown-pure.ts';

describe('markdown URL sanitization', () => {
  it('allows http, https, and mailto URLs and blocks unsafe schemes', () => {
    assert.equal(sanitizeMarkdownUrl('https://example.com/path?a=1'), 'https://example.com/path?a=1');
    assert.equal(sanitizeMarkdownUrl('http://localhost:20127/health'), 'http://localhost:20127/health');
    assert.equal(sanitizeMarkdownUrl('mailto:dev@example.com'), 'mailto:dev@example.com');

    assert.equal(sanitizeMarkdownUrl('javascript:alert(1)'), null);
    assert.equal(sanitizeMarkdownUrl('JAVASCRIPT:alert(1)'), null);
    assert.equal(sanitizeMarkdownUrl('data:text/html,<script>alert(1)</script>'), null);
    assert.equal(sanitizeMarkdownUrl('vbscript:msgbox(1)'), null);
    assert.equal(sanitizeMarkdownUrl('//evil.example/payload'), null);
    assert.equal(sanitizeMarkdownUrl('https://example.com/\nfoo'), null);
    assert.equal(sanitizeMarkdownUrl('   '), null);
  });
});

describe('markdown inline parser', () => {
  it('parses emphasis, bold, bold+italic, strikethrough, code spans, breaks, and escapes', () => {
    const nodes = parseInline('**bold** *em* ***both*** ~~gone~~ `a *b* c` \\*lit\\*\nnext');
    assert.deepEqual(nodes, [
      { type: 'strong', children: [{ type: 'text', value: 'bold' }] },
      { type: 'text', value: ' ' },
      { type: 'em', children: [{ type: 'text', value: 'em' }] },
      { type: 'text', value: ' ' },
      { type: 'strong', children: [{ type: 'em', children: [{ type: 'text', value: 'both' }] }] },
      { type: 'text', value: ' ' },
      { type: 'del', children: [{ type: 'text', value: 'gone' }] },
      { type: 'text', value: ' ' },
      { type: 'code', value: 'a *b* c' },
      { type: 'text', value: ' *lit*' },
      { type: 'br' },
      { type: 'text', value: 'next' }
    ]);
  });

  it('does not treat snake_case underscores as emphasis', () => {
    assert.deepEqual(parseInline('foo_bar_baz'), [{ type: 'text', value: 'foo_bar_baz' }]);
  });

  it('parses safe links including balanced parentheses and leaves unsafe links as plain text', () => {
    assert.deepEqual(parseInline('[docs](https://en.wikipedia.org/wiki/Foo_(bar) "Docs")'), [
      {
        type: 'link',
        href: 'https://en.wikipedia.org/wiki/Foo_(bar)',
        children: [{ type: 'text', value: 'docs' }]
      }
    ]);
    assert.deepEqual(parseInline('[click](javascript:alert(1))'), [
      { type: 'text', value: '[click](javascript:alert(1))' }
    ]);
  });

  it('keeps raw HTML as escaped text nodes', () => {
    const html = '<script>alert(1)</script> <img src=x onerror=alert(1)>';
    assert.deepEqual(parseInline(html), [{ type: 'text', value: html }]);
  });

  it('handles multi-backtick code spans containing single backticks', () => {
    assert.deepEqual(parseInline('``use `code` here``'), [
      { type: 'code', value: 'use `code` here' }
    ]);
  });
});

describe('markdown block parser', () => {
  it('returns empty array for empty input', () => {
    assert.deepEqual(parseMarkdown(''), []);
    assert.deepEqual(parseMarkdown('   \n\n  '), []);
  });

  it('parses headings h1 through h6 and strips closing hashes only after whitespace', () => {
    const blocks = parseMarkdown('# One\n## Two ##\n### C#\n###### Six');
    assert.deepEqual(blocks, [
      { type: 'heading', level: 1, children: [{ type: 'text', value: 'One' }] },
      { type: 'heading', level: 2, children: [{ type: 'text', value: 'Two' }] },
      { type: 'heading', level: 3, children: [{ type: 'text', value: 'C#' }] },
      { type: 'heading', level: 6, children: [{ type: 'text', value: 'Six' }] }
    ]);
  });

  it('does not treat hashtags without space as headings', () => {
    assert.deepEqual(parseMarkdown('#hashtag'), [
      { type: 'paragraph', children: [{ type: 'text', value: '#hashtag' }] }
    ]);
  });

  it('parses fenced code blocks (backtick, tilde, longer fence, and unclosed streaming fence)', () => {
    const closed = parseMarkdown('```ts\nconst x = 1;\n```\n\n~~~sh\necho hi\n~~~\n\n````md\n```js\n1\n```\n````');
    assert.deepEqual(closed, [
      { type: 'code', lang: 'ts', value: 'const x = 1;' },
      { type: 'code', lang: 'sh', value: 'echo hi' },
      { type: 'code', lang: 'md', value: '```js\n1\n```' }
    ]);

    const streaming = parseMarkdown('Intro\n```python\nprint("hi")');
    assert.deepEqual(streaming, [
      { type: 'paragraph', children: [{ type: 'text', value: 'Intro' }] },
      { type: 'code', lang: 'python', value: 'print("hi")' }
    ]);
  });

  it('parses unordered, ordered, and nested lists', () => {
    const blocks = parseMarkdown('- parent\n  - child **one**\n  - child two\n\n3. third\n4. fourth');
    assert.deepEqual(blocks, [
      {
        type: 'list',
        ordered: false,
        start: 1,
        items: [
          {
            blocks: [
              { type: 'paragraph', children: [{ type: 'text', value: 'parent' }] },
              {
                type: 'list',
                ordered: false,
                start: 1,
                items: [
                  {
                    blocks: [
                      {
                        type: 'paragraph',
                        children: [
                          { type: 'text', value: 'child ' },
                          { type: 'strong', children: [{ type: 'text', value: 'one' }] }
                        ]
                      }
                    ]
                  },
                  {
                    blocks: [{ type: 'paragraph', children: [{ type: 'text', value: 'child two' }] }]
                  }
                ]
              }
            ]
          }
        ]
      },
      {
        type: 'list',
        ordered: true,
        start: 3,
        items: [
          { blocks: [{ type: 'paragraph', children: [{ type: 'text', value: 'third' }] }] },
          { blocks: [{ type: 'paragraph', children: [{ type: 'text', value: 'fourth' }] }] }
        ]
      }
    ]);
  });

  it('parses nested blockquotes and horizontal rules', () => {
    const blocks = parseMarkdown('> quote line\n> > inner\n\n---');
    assert.deepEqual(blocks, [
      {
        type: 'blockquote',
        blocks: [
          { type: 'paragraph', children: [{ type: 'text', value: 'quote line' }] },
          {
            type: 'blockquote',
            blocks: [{ type: 'paragraph', children: [{ type: 'text', value: 'inner' }] }]
          }
        ]
      },
      { type: 'hr' }
    ]);
  });

  it('parses GFM tables with alignments, escaped pipes, and uneven row lengths', () => {
    const md = [
      '| Name | Score | Status |',
      '| :--- | :---: | ---: |',
      '| a \\| b | **9** |',
      '| ok | 10 | pass | extra |'
    ].join('\n');
    const blocks = parseMarkdown(md);
    assert.deepEqual(blocks, [
      {
        type: 'table',
        alignments: ['left', 'center', 'right'],
        header: [
          [{ type: 'text', value: 'Name' }],
          [{ type: 'text', value: 'Score' }],
          [{ type: 'text', value: 'Status' }]
        ],
        rows: [
          [
            [{ type: 'text', value: 'a | b' }],
            [{ type: 'strong', children: [{ type: 'text', value: '9' }] }],
            []
          ],
          [
            [{ type: 'text', value: 'ok' }],
            [{ type: 'text', value: '10' }],
            [{ type: 'text', value: 'pass' }]
          ]
        ]
      }
    ]);
  });
});

describe('chat markdown UI safety invariants', () => {
  it('never uses @html or inline style attributes in chat markdown components', async () => {
    const fsSpecifier: string = 'node:fs/promises';
    const fs = (await import(fsSpecifier)) as {
      readFile(url: URL, encoding: string): Promise<string>;
    };
    const files = [
      '../src/features/dashboard/ui/ChatMarkdown.svelte',
      '../src/features/dashboard/ui/ChatMarkdownInline.svelte',
      '../src/features/dashboard/ui/ChatThreadPane.svelte'
    ];
    for (const rel of files) {
      const src = await fs.readFile(new URL(rel, import.meta.url), 'utf8');
      assert.equal(src.includes('{@html'), false, `${rel} must not use {@html`);
      assert.equal(/\bstyle\s*=/.test(src), false, `${rel} must not use inline style attributes`);
    }
  });
});
