export interface ListItemContainer<TBlock> {
  blocks: TBlock[];
}

export interface ListBlockContainer<TBlock> {
  type: 'list';
  ordered: boolean;
  start: number;
  items: ListItemContainer<TBlock>[];
}

export const LIST_MARKER_RE = /^( *)([-*+]|\d{1,9}[.)])(?:[ \t]+(.*)|[ \t]*)$/;

function markerInfo(marker: string): { ordered: boolean; start: number } {
  if (marker === '-' || marker === '*' || marker === '+') {
    return { ordered: false, start: 1 };
  }
  return { ordered: true, start: Number.parseInt(marker, 10) || 1 };
}

function shouldKeepBlankLine(nextLine: string | undefined, baseIndent: number, contentIndent: number): boolean {
  if (nextLine === undefined) return false;
  const nextMarker = LIST_MARKER_RE.exec(nextLine);
  if (nextMarker && nextMarker[1].length > baseIndent) return true;
  const nextSpaces = nextLine.match(/^ */)?.[0].length ?? 0;
  return nextSpaces >= contentIndent;
}

function dedentListLine(
  line: string,
  baseIndent: number,
  contentIndent: number,
  startsBlock: (line: string) => boolean
): string | null {
  const nestedMarker = LIST_MARKER_RE.exec(line);
  if (nestedMarker && nestedMarker[1].length <= baseIndent) return null;

  const leadingSpaces = line.match(/^ */)?.[0].length ?? 0;
  if (leadingSpaces >= contentIndent) return line.slice(contentIndent);
  if (nestedMarker && nestedMarker[1].length > baseIndent) {
    return line.slice(Math.min(leadingSpaces, baseIndent + 2));
  }
  if (leadingSpaces > baseIndent) return line.slice(leadingSpaces);

  // Lazy continuation for plain text directly under a list item.
  if (startsBlock(line)) return null;
  return line.trimStart();
}

function collectListItemLines(
  lines: readonly string[],
  start: number,
  firstBody: string,
  baseIndent: number,
  contentIndent: number,
  startsBlock: (line: string) => boolean
): { itemLines: string[]; next: number } {
  const itemLines: string[] = [firstBody];
  let i = start;

  while (i < lines.length) {
    const line = lines[i];
    if (line.trim() === '') {
      if (!shouldKeepBlankLine(lines[i + 1], baseIndent, contentIndent)) {
        i++;
        break;
      }
      itemLines.push('');
      i++;
      continue;
    }

    const nextLine = dedentListLine(line, baseIndent, contentIndent, startsBlock);
    if (nextLine === null) break;
    itemLines.push(nextLine);
    i++;
  }

  return { itemLines, next: i };
}

/** Parse consecutive list items sharing indentation and ordered/unordered marker kind. */
export function parseList<TBlock>(
  lines: readonly string[],
  start: number,
  parseInnerBlocks: (lines: readonly string[]) => TBlock[],
  startsBlock: (line: string) => boolean
): { node: ListBlockContainer<TBlock>; next: number } {
  const firstMatch = LIST_MARKER_RE.exec(lines[start])!;
  const baseIndent = firstMatch[1].length;
  const info = markerInfo(firstMatch[2]);
  const items: ListItemContainer<TBlock>[] = [];
  let i = start;

  while (i < lines.length) {
    const match = LIST_MARKER_RE.exec(lines[i]);
    if (!match || match[1].length !== baseIndent || markerInfo(match[2]).ordered !== info.ordered) {
      break;
    }

    const contentIndent = Math.max(baseIndent + 2, match[1].length + match[2].length + 1);
    const collected = collectListItemLines(lines, i + 1, match[3] ?? '', baseIndent, contentIndent, startsBlock);
    items.push({ blocks: parseInnerBlocks(collected.itemLines) });
    i = collected.next;
  }

  return { node: { type: 'list', ordered: info.ordered, start: info.start, items }, next: i };
}
