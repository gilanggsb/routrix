import { parseInline, type InlineNode } from './markdown-inline.ts';

export type TableAlign = 'left' | 'center' | 'right' | null;

export interface TableBlockNode {
  type: 'table';
  alignments: TableAlign[];
  header: InlineNode[][];
  rows: InlineNode[][][];
}

const TABLE_DELIM_CELL_RE = /^:?-{1,}:?$/;

function splitTableRow(line: string): string[] {
  let trimmed = line.trim();
  if (trimmed.startsWith('|')) trimmed = trimmed.slice(1);
  if (trimmed.endsWith('|') && !trimmed.endsWith('\\|')) trimmed = trimmed.slice(0, -1);

  const cells: string[] = [];
  let current = '';
  for (let i = 0; i < trimmed.length; i++) {
    const ch = trimmed[i];
    if (ch === '\\' && trimmed[i + 1] === '|') {
      current += '|';
      i++;
      continue;
    }
    if (ch === '|') {
      cells.push(current.trim());
      current = '';
      continue;
    }
    current += ch;
  }
  cells.push(current.trim());
  return cells;
}

function parseTableDelimiter(line: string): TableAlign[] | null {
  if (!line.includes('|') && !line.includes('-')) return null;
  const rawCells = splitTableRow(line);
  if (rawCells.length === 0) return null;
  const alignments: TableAlign[] = [];
  for (const cell of rawCells) {
    if (!TABLE_DELIM_CELL_RE.test(cell)) return null;
    const left = cell.startsWith(':');
    const right = cell.endsWith(':');
    if (left && right) alignments.push('center');
    else if (right) alignments.push('right');
    else if (left) alignments.push('left');
    else alignments.push(null);
  }
  return alignments;
}

/** Return column alignments when lines[index] and lines[index + 1] start a GFM table. */
export function isTableStart(lines: readonly string[], index: number): TableAlign[] | null {
  const headerLine = lines[index];
  const delimLine = lines[index + 1];
  if (!headerLine || !delimLine || !headerLine.includes('|')) return null;
  const alignments = parseTableDelimiter(delimLine);
  if (!alignments) return null;
  const headerCells = splitTableRow(headerLine);
  return headerCells.length === alignments.length ? alignments : null;
}

function normalizeRowCells(raw: string[], count: number): InlineNode[][] {
  const cells: InlineNode[][] = [];
  for (let i = 0; i < count; i++) {
    cells.push(parseInline(raw[i] ?? ''));
  }
  return cells;
}

/** Parse a GFM table starting at `start` using the precomputed header alignments. */
export function parseTable(
  lines: readonly string[],
  start: number,
  alignments: TableAlign[],
  isStopLine: (line: string) => boolean
): { node: TableBlockNode; next: number } {
  const colCount = alignments.length;
  const header = normalizeRowCells(splitTableRow(lines[start]), colCount);
  const rows: InlineNode[][][] = [];
  let i = start + 2;

  while (i < lines.length && lines[i].trim() !== '' && lines[i].includes('|')) {
    if (isStopLine(lines[i])) break;
    rows.push(normalizeRowCells(splitTableRow(lines[i]), colCount));
    i++;
  }

  return { node: { type: 'table', alignments, header, rows }, next: i };
}
