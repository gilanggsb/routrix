import { asRecord, text } from './privacy-util.ts';

export interface PrivacyScanFinding {
  category: string;
  ruleId: string;
  start: number;
  end: number;
  action: string;
}

/** Parse the POST /api/privacy/scan body. Entries with bad offsets are dropped. */
export function parseScanFindings(body: unknown): PrivacyScanFinding[] {
  const obj = asRecord(body);
  if (!obj || !Array.isArray(obj.findings)) return [];
  const findings: PrivacyScanFinding[] = [];
  for (const item of obj.findings) {
    const f = asRecord(item);
    if (!f || typeof f.start !== 'number' || typeof f.end !== 'number') continue;
    if (!Number.isInteger(f.start) || !Number.isInteger(f.end) || f.end <= f.start) continue;
    findings.push({
      category: text(f.category),
      ruleId: text(f.ruleId),
      start: f.start,
      end: f.end,
      action: text(f.action)
    });
  }
  return findings;
}

export interface PrivacyScanResult {
  findings: PrivacyScanFinding[];
  /** The model failed or ran out of time: only the regex rules ran. */
  nerPartial: boolean;
}

/** Parse the scan body with its `nerPartial` flag. */
export function parseScanResult(body: unknown): PrivacyScanResult {
  return { findings: parseScanFindings(body), nerPartial: asRecord(body)?.nerPartial === true };
}

export interface HighlightSegment {
  text: string;
  finding: PrivacyScanFinding | null;
}

/**
 * Split text into plain and highlighted segments. Offsets are UTF-16 code units, so they
 * index the JS string directly. Overlaps and out-of-range findings are clamped.
 */
export function buildHighlightSegments(
  source: string,
  findings: readonly PrivacyScanFinding[]
): HighlightSegment[] {
  const sorted = [...findings].sort((a, b) => a.start - b.start || b.end - a.end);
  const segments: HighlightSegment[] = [];
  let cursor = 0;
  for (const finding of sorted) {
    const start = Math.max(finding.start, cursor);
    const end = Math.min(finding.end, source.length);
    if (start >= end) continue;
    if (start > cursor) segments.push({ text: source.slice(cursor, start), finding: null });
    segments.push({ text: source.slice(start, end), finding });
    cursor = end;
  }
  if (cursor < source.length) segments.push({ text: source.slice(cursor), finding: null });
  return segments;
}

export const SCAN_BUSY_MESSAGE =
  'The name and address model is busy. Wait a moment and scan again. Nothing was checked.';
export const SCAN_FAILED_MESSAGE = 'The scan failed. Nothing was checked. Try again.';
export const SCAN_PARTIAL_MESSAGE =
  'Names and addresses were not checked: the model failed or ran out of time. ' +
  'Only the regex rules ran. Scan again to retry the model.';

/** Error text for a failed scan. Busy and a failed scan are never shown as "no findings". */
export function scanErrorMessage(status: number, error: string): string {
  if (status === 429) return SCAN_BUSY_MESSAGE;
  if (status === 502) return SCAN_FAILED_MESSAGE;
  return error;
}
