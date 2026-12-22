import { parseInline, sanitizeMarkdownUrl, type InlineNode } from './markdown-inline.ts';
import {
  LIST_MARKER_RE,
  parseList,
  type ListBlockContainer,
  type ListItemContainer
} from './markdown-list.ts';
import { isTableStart, parseTable, type TableAlign, type TableBlockNode } from './markdown-table.ts';

export { parseInline, sanitizeMarkdownUrl, type InlineNode, type TableAlign };

export type ListItemNode = ListItemContainer<BlockNode>;

export type BlockNode =
  | { type: 'heading'; level: 1 | 2 | 3 | 4 | 5 | 6; children: InlineNode[] }
  | { type: 'paragraph'; children: InlineNode[] }
  | { type: 'code'; lang: string; value: string }
  | { type: 'blockquote'; blocks: BlockNode[] }
  | ListBlockContainer<BlockNode>
  | TableBlockNode
  | { type: 'hr' };

const HEADING_RE = /^ {0,3}(#{1,6})(?:[ \t]+(.*))?[ \t]*$/;
const FENCE_RE = /^ {0,3}(`{3,}|~{3,})(.*)$/;
const HR_RE = /^ {0,3}(?:(\*[ \t]*){3,}|(-[ \t]*){3,}|(_[ \t]*){3,})$/;

function matchFenceOpen(line: string): { char: '`' | '~'; len: number; lang: string } | null {
  const match = FENCE_RE.exec(line);
  if (!match) return null;
  const marker = match[1];
  const info = match[2].trim();
  if (marker[0] === '`' && info.includes('`')) return null;
  const lang = info.split(/\s+/)[0] ?? '';
  return { char: marker[0] as '`' | '~', len: marker.length, lang };
}

function isFenceClose(line: string, char: '`' | '~', len: number): boolean {
  const re = new RegExp(`^ {0,3}${char}{${len},}[ \t]*$`);
  return re.test(line);
}

function isTableStopLine(line: string): boolean {
  return Boolean(matchFenceOpen(line) || HEADING_RE.test(line) || HR_RE.test(line));
}

function parseCodeBlock(
  lines: readonly string[],
  start: number,
  open: { char: '`' | '~'; len: number; lang: string }
): { node: BlockNode; next: number } {
  const codeLines: string[] = [];
  let i = start + 1;
  while (i < lines.length) {
    if (isFenceClose(lines[i], open.char, open.len)) {
      i++;
      break;
    }
    codeLines.push(lines[i]);
    i++;
  }
  return { node: { type: 'code', lang: open.lang, value: codeLines.join('\n') }, next: i };
}

function parseBlockquote(lines: readonly string[], start: number): { node: BlockNode; next: number } {
  const inner: string[] = [];
  let i = start;
  while (i < lines.length && /^ {0,3}>/.test(lines[i])) {
    inner.push(lines[i].replace(/^ {0,3}> ?/, ''));
    i++;
  }
  return { node: { type: 'blockquote', blocks: parseBlocks(inner) }, next: i };
}

function isNonListBlockStart(line: string): boolean {
  return Boolean(matchFenceOpen(line) || HEADING_RE.test(line) || HR_RE.test(line) || /^ {0,3}>/.test(line));
}

function isBlockBoundary(lines: readonly string[], index: number): boolean {
  const line = lines[index];
  if (line.trim() === '' || isNonListBlockStart(line) || LIST_MARKER_RE.test(line)) return true;
  return Boolean(isTableStart(lines, index));
}

function parseHeadingLine(line: string): BlockNode | null {
  const match = HEADING_RE.exec(line);
  if (!match) return null;
  const level = Math.min(6, Math.max(1, match[1].length)) as 1 | 2 | 3 | 4 | 5 | 6;
  const text = (match[2] ?? '').replace(/[ \t]+#+[ \t]*$/, '').trim();
  return { type: 'heading', level, children: parseInline(text) };
}

function matchBlock(lines: readonly string[], start: number): { node: BlockNode; next: number } | null {
  const line = lines[start];
  const fence = matchFenceOpen(line);
  if (fence) return parseCodeBlock(lines, start, fence);

  const heading = parseHeadingLine(line);
  if (heading) return { node: heading, next: start + 1 };

  if (HR_RE.test(line)) return { node: { type: 'hr' }, next: start + 1 };
  if (/^ {0,3}>/.test(line)) return parseBlockquote(lines, start);

  const tableAligns = isTableStart(lines, start);
  if (tableAligns) return parseTable(lines, start, tableAligns, isTableStopLine);

  if (LIST_MARKER_RE.test(line)) {
    return parseList(lines, start, parseBlocks, isNonListBlockStart);
  }
  return null;
}

function parseBlocks(lines: readonly string[]): BlockNode[] {
  const blocks: BlockNode[] = [];
  let i = 0;

  while (i < lines.length) {
    if (lines[i].trim() === '') {
      i++;
      continue;
    }

    const matched = matchBlock(lines, i);
    if (matched) {
      blocks.push(matched.node);
      i = matched.next;
      continue;
    }

    const paraLines: string[] = [lines[i]];
    i++;
    while (i < lines.length && !isBlockBoundary(lines, i)) {
      paraLines.push(lines[i]);
      i++;
    }
    blocks.push({ type: 'paragraph', children: parseInline(paraLines.join('\n')) });
  }

  return blocks;
}

/** Parse a markdown document string into a typed block AST for safe Svelte rendering. */
export function parseMarkdown(source: string): BlockNode[] {
  if (!source) return [];
  const normalized = source.replace(/\r\n?/g, '\n');
  return parseBlocks(normalized.split('\n'));
}
