export type InlineNode =
  | { type: 'text'; value: string }
  | { type: 'strong'; children: InlineNode[] }
  | { type: 'em'; children: InlineNode[] }
  | { type: 'del'; children: InlineNode[] }
  | { type: 'code'; value: string }
  | { type: 'link'; href: string; children: InlineNode[] }
  | { type: 'br' };

const ALLOWED_PROTOCOLS = new Set(['http:', 'https:', 'mailto:']);
const ESCAPABLE_CHARS = new Set(['\\', '`', '*', '_', '{', '}', '[', ']', '(', ')', '#', '+', '-', '.', '!', '|', '~', '>']);

/** Allow only http, https, and mailto URLs so untrusted markdown cannot emit scriptable links. */
export function sanitizeMarkdownUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return null;
  if (trimmed.startsWith('//')) return null;
  // Reject control characters or embedded whitespace that can confuse protocol parsing.
  for (let i = 0; i < trimmed.length; i++) {
    const code = trimmed.charCodeAt(i);
    if (code <= 0x20 || code === 0x7f) return null;
  }
  try {
    const parsed = new URL(trimmed);
    return ALLOWED_PROTOCOLS.has(parsed.protocol) ? parsed.href : null;
  } catch {
    return null;
  }
}

function appendText(nodes: InlineNode[], value: string): void {
  if (!value) return;
  const last = nodes[nodes.length - 1];
  if (last && last.type === 'text') {
    last.value += value;
  } else {
    nodes.push({ type: 'text', value });
  }
}

function matchCodeSpan(text: string, start: number): { value: string; next: number } | null {
  let tickEnd = start;
  while (tickEnd < text.length && text[tickEnd] === '`') tickEnd++;
  const fenceLen = tickEnd - start;
  const closeFence = '`'.repeat(fenceLen);

  let search = tickEnd;
  while (search < text.length) {
    const found = text.indexOf(closeFence, search);
    if (found === -1) return null;
    const before = text[found - 1];
    const after = text[found + fenceLen];
    if (before !== '`' && after !== '`') {
      let content = text.slice(tickEnd, found);
      if (content.length >= 2 && content.startsWith(' ') && content.endsWith(' ') && content.trim() !== '') {
        content = content.slice(1, -1);
      }
      return { value: content, next: found + fenceLen };
    }
    search = found + 1;
  }
  return null;
}

function findBalancedEnd(text: string, start: number, openChar: string, closeChar: string): number {
  let depth = 0;
  for (let i = start; i < text.length; i++) {
    const ch = text[i];
    if (ch === '\\' && i + 1 < text.length) {
      i++;
      continue;
    }
    if (ch === openChar) depth++;
    else if (ch === closeChar) {
      depth--;
      if (depth === 0) return i;
    }
  }
  return -1;
}

function matchLink(text: string, start: number): { node: InlineNode; next: number } | null {
  const labelEnd = findBalancedEnd(text, start, '[', ']');
  if (labelEnd === -1 || text[labelEnd + 1] !== '(') return null;

  const urlEnd = findBalancedEnd(text, labelEnd + 1, '(', ')');
  if (urlEnd === -1) return null;

  const rawLabel = text.slice(start + 1, labelEnd);
  const rawDest = text.slice(labelEnd + 2, urlEnd).trim();
  const destToken = rawDest.startsWith('<') && rawDest.endsWith('>') ? rawDest.slice(1, -1) : rawDest.split(/\s+/)[0] ?? '';
  const safeHref = sanitizeMarkdownUrl(destToken);
  if (!safeHref) return null;

  return {
    node: { type: 'link', href: safeHref, children: parseInline(rawLabel) },
    next: urlEnd + 1
  };
}

function isWordChar(ch: string | undefined): boolean {
  return ch !== undefined && /[A-Za-z0-9]/.test(ch);
}

function findClosingDelimiter(text: string, start: number, marker: string): number {
  let search = start;
  while (search <= text.length - marker.length) {
    const idx = text.indexOf(marker, search);
    if (idx === -1) return -1;
    if (text[idx - 1] === '\\') {
      search = idx + 1;
      continue;
    }
    // Avoid splitting inner double/triple markers on single '*' or '_'.
    if (marker.length === 1 && text[idx + 1] === marker) {
      search = idx + 2;
      continue;
    }
    if (marker.startsWith('_') && isWordChar(text[idx + marker.length])) {
      search = idx + 1;
      continue;
    }
    if (idx > start && !/\s/.test(text[idx - 1])) {
      return idx;
    }
    search = idx + 1;
  }
  return -1;
}

function matchDelimited(text: string, start: number): { node: InlineNode; next: number } | null {
  const ch = text[start];
  if (ch !== '*' && ch !== '_' && ch !== '~') return null;

  if (ch === '~') {
    if (text[start + 1] !== '~' || text[start + 2] === undefined || /\s/.test(text[start + 2])) {
      return null;
    }
    const close = findClosingDelimiter(text, start + 2, '~~');
    if (close === -1) return null;
    return {
      node: { type: 'del', children: parseInline(text.slice(start + 2, close)) },
      next: close + 2
    };
  }

  if (ch === '_' && isWordChar(text[start - 1])) return null;

  const isTriple = text.startsWith(ch.repeat(3), start);
  const isDouble = !isTriple && text.startsWith(ch.repeat(2), start);
  const marker = isTriple ? ch.repeat(3) : isDouble ? ch.repeat(2) : ch;
  const contentStart = start + marker.length;
  if (contentStart >= text.length || /\s/.test(text[contentStart])) return null;

  const close = findClosingDelimiter(text, contentStart, marker);
  if (close === -1) return null;
  const inner = parseInline(text.slice(contentStart, close));

  if (isTriple) {
    return {
      node: { type: 'strong', children: [{ type: 'em', children: inner }] },
      next: close + marker.length
    };
  }
  return {
    node: { type: isDouble ? 'strong' : 'em', children: inner },
    next: close + marker.length
  };
}

function consumeInlineToken(text: string, i: number, nodes: InlineNode[]): number | null {
  const ch = text[i];
  if (ch === '\n') {
    nodes.push({ type: 'br' });
    return i + 1;
  }
  if (ch === '\\' && i + 1 < text.length && ESCAPABLE_CHARS.has(text[i + 1])) {
    appendText(nodes, text[i + 1]);
    return i + 2;
  }
  if (ch === '`') {
    const code = matchCodeSpan(text, i);
    if (code) {
      nodes.push({ type: 'code', value: code.value });
      return code.next;
    }
    let runEnd = i;
    while (runEnd < text.length && text[runEnd] === '`') runEnd++;
    appendText(nodes, text.slice(i, runEnd));
    return runEnd;
  }
  if (ch === '[') {
    const link = matchLink(text, i);
    if (link) {
      nodes.push(link.node);
      return link.next;
    }
  }
  const delimited = matchDelimited(text, i);
  if (delimited) {
    nodes.push(delimited.node);
    return delimited.next;
  }
  return null;
}

/** Parse inline markdown constructs into typed nodes without producing raw HTML. */
export function parseInline(text: string): InlineNode[] {
  const nodes: InlineNode[] = [];
  let i = 0;

  while (i < text.length) {
    const next = consumeInlineToken(text, i, nodes);
    if (next !== null) {
      i = next;
      continue;
    }
    appendText(nodes, text[i]);
    i++;
  }

  return nodes;
}
